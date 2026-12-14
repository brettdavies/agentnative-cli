//! The wave scheduler end to end: discovery, the reachability gate, the two
//! waves and their antecedent gating, the wave-2 context, the optional
//! re-tag, the locality DNS gate, unported handlers, and the deadline
//! against a target that tarpits or trickles.
//!
//! The handlers here are stand-ins: each fetches `__probe/<check id>` on
//! the target and turns the answer into an outcome, with a 200 JSON body
//! taken verbatim as the evidence row, so a scenario shapes wave-1
//! evidence through mock rules alone.

#![cfg(feature = "web")]

use std::collections::BTreeSet;
use std::io::{self, Cursor, Read};
use std::net::IpAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use agentnative::panics::panic_message;
use agentnative::web_audit::audit_resolver::AuditResolver;
use agentnative::web_audit::credential::{Credential, TokenSource};
use agentnative::web_audit::engine::{
    DEGRADED_PER_CHECK_TIMEOUT, EXTERNAL_DNS_OPTED_OUT, EXTERNAL_DNS_WITHHELD, FetchHandle,
    HandlerContext, HandlerSet, ProbeOutcome, ProbeStatus, ProgressSink, RunInput, RunOutcome,
    RunReport, Unported, run_web_audit,
};
use agentnative::web_audit::fetch::FetchInit;
use agentnative::web_audit::handlers::default_handlers;
use agentnative::web_audit::headers::Headers;
use agentnative::web_audit::locality::{Locality, Resolver};
use agentnative::web_audit::mock::{MockResponse, MockRule, MockTransport};
use agentnative::web_audit::registry::{
    AntecedentToken, CHECKS, EvalBinding, HANDLER_KINDS, HandlerBinding, MCP_DISCOVERY, WebCheck,
};
use agentnative::web_audit::scorecard::{
    DeclaredSiteType, EngineResult, EvidenceItem, NaReason, ScorecardStatus,
};
use agentnative::web_audit::token_host::TokenHost;
use agentnative::web_audit::transport::{Request, Response, Transport, TransportError};
use serde_json::{Value, json};

const BASE: &str = "https://example.com/";
const UA: &str = "anc-web-audit-test/0 (+https://anc.dev/audit)";
const HTML: &str = "<!doctype html><html><head><meta name=\"description\" content=\"x\"></head><body>hi</body></html>";

struct PublicResolver;

impl Resolver for PublicResolver {
    fn resolve(&self, _host: &str) -> Result<Vec<IpAddr>, String> {
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }
}

fn handle(transport: Arc<dyn Transport + Send + Sync>) -> FetchHandle {
    FetchHandle::new(transport, Arc::new(PublicResolver), UA)
}

fn html(status: u16) -> MockResponse {
    MockResponse::ok(
        status,
        &[("content-type", "text/html; charset=utf-8")],
        HTML.as_bytes(),
    )
}

fn json_body(value: Value) -> MockResponse {
    MockResponse::ok(
        200,
        &[("content-type", "application/json")],
        value.to_string().as_bytes(),
    )
}

/// The mock URL of a site path, with or without its leading slash.
fn site_path(path: &str) -> String {
    format!("{BASE}{}", path.trim_start_matches('/'))
}

fn probe_rule(id: &str) -> MockRule {
    MockRule::new("GET", &format!("{BASE}__probe/{id}"))
}

// Stand-in handlers.

fn probe(check: &WebCheck, ctx: &HandlerContext) -> ProbeOutcome {
    let url = format!("{}__probe/{}", ctx.base, check.id);
    let resp = ctx
        .fetch
        .fetch(&url, &FetchInit::default(), &ctx.fetch_options(None));
    match resp.status {
        None => ProbeOutcome::error(resp.error.as_deref().unwrap_or("fetch failed")),
        Some(200) => {
            let mut item: EvidenceItem = serde_json::from_str(&resp.body).unwrap_or_default();
            item.entry("status").or_insert(json!(200));
            item.entry("url").or_insert(json!(url));
            ProbeOutcome::new(ProbeStatus::Pass, vec![item])
        }
        Some(status) => {
            let mut item = EvidenceItem::new();
            item.insert("status".to_string(), json!(status));
            item.insert("url".to_string(), json!(url));
            ProbeOutcome::new(ProbeStatus::Absent, vec![item])
        }
    }
}

fn probe_with(
    check: &WebCheck,
    ctx: &HandlerContext,
    extra: impl FnOnce(&HandlerContext, &mut EvidenceItem),
) -> ProbeOutcome {
    let mut outcome = probe(check, ctx);
    if let Some(item) = outcome.evidence.first_mut() {
        extra(ctx, item);
    }
    outcome
}

/// Every registry kind and the eval rule, each recording the slice of
/// context it would consume.
fn stand_in_handlers() -> Arc<HandlerSet> {
    let mut set = HandlerSet::new();
    for kind in HANDLER_KINDS {
        set.register(kind, probe);
    }
    set.register_eval("api-description", probe);
    set.register("scoped-llms", |check, ctx| {
        probe_with(check, ctx, |ctx, item| {
            item.insert("scoped_dirs".to_string(), json!(*ctx.scoped_dirs));
        })
    });
    set.register("llms-txt-quality", |check, ctx| {
        probe_with(check, ctx, |ctx, item| {
            item.insert(
                "retained".to_string(),
                json!(ctx.retained_bodies.get("llms-txt")),
            );
        })
    });
    set.register("api-hygiene", |check, ctx| {
        probe_with(check, ctx, |ctx, item| {
            item.insert(
                "retained".to_string(),
                json!(ctx.retained_bodies.get("openapi")),
            );
        })
    });
    set.register("mcp", |check, ctx| {
        probe_with(check, ctx, |ctx, item| {
            item.insert("session".to_string(), json!(ctx.mcp_session_id));
            item.insert("endpoint".to_string(), json!(ctx.mcp_endpoint));
            item.insert(
                "lane".to_string(),
                json!(format!("{:?}", ctx.mcp_lanes.modern)),
            );
            item.insert(
                "legacy_advertised".to_string(),
                json!(ctx.mcp_lanes.legacy_advertised),
            );
        })
    });
    set.register("dns-doh", probe);
    set.register_eval("legacy-alias-redirects", probe);
    Arc::new(set)
}

// Scenarios.

/// Root HTML, an MCP card, and JSON-shaped wave-1 sources.
fn healthy_rules() -> Vec<MockRule> {
    vec![
        MockRule::new("GET", BASE).response(html(200)),
        MockRule::new("GET", &site_path(MCP_DISCOVERY.well_known[0]))
            .response(json_body(json!({ "mcp_endpoint": "/mcp" }))),
        MockRule::new("POST", &site_path("/mcp"))
            .body_contains("notifications/initialized")
            .response(MockResponse::ok(202, &[], b"")),
        probe_rule("llms-txt").response(json_body(json!({
            "body": "# X\n- [Guide](/docs/guide.md)\n- [Ref](/api/v1/ref)\n"
        }))),
        probe_rule("sitemap").response(json_body(json!({
            "body": "<urlset><url><loc>https://example.com/blog/post</loc></url></urlset>"
        }))),
        probe_rule("openapi").response(json_body(json!({ "body": "{\"openapi\":\"3.1.0\"}" }))),
        probe_rule("mcp-initialize").response(json_body(json!({
            "session_id": "sess-1",
            "capabilities": ["tools", "resources"]
        }))),
        probe_rule("mcp-server-discover")
            .response(json_body(json!({ "supported_versions": ["2026-07-28"] }))),
    ]
}

fn healthy_transport() -> Arc<MockTransport> {
    Arc::new(MockTransport::new(healthy_rules(), html(200)))
}

fn input<'a>(
    transport: Arc<dyn Transport + Send + Sync>,
    handlers: Arc<HandlerSet>,
) -> RunInput<'a> {
    let mut input = RunInput::new(BASE, handle(transport), handlers);
    input.per_check_timeout = Duration::from_secs(2);
    input.per_audit_deadline = Duration::from_secs(20);
    input.spec_version = "test".to_string();
    input
}

fn complete(outcome: RunOutcome) -> Box<RunReport> {
    match outcome {
        RunOutcome::Complete(report) => report,
        RunOutcome::Unreachable { reason, .. } => panic!("unreachable: {reason}"),
    }
}

fn row<'a>(report: &'a RunReport, id: &str) -> &'a EngineResult {
    report
        .results
        .iter()
        .find(|r| r.check.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn raw<'a>(report: &'a RunReport, id: &str, key: &str) -> Option<&'a Value> {
    row(report, id).raw_evidence.first()?.get(key)
}

#[derive(Default)]
struct Collected {
    discovery: Vec<Option<String>>,
    ids: Vec<&'static str>,
}

impl ProgressSink for Collected {
    fn discovery(&mut self, endpoint: Option<&str>) {
        self.discovery.push(endpoint.map(str::to_string));
    }
    fn result(&mut self, result: &EngineResult) {
        self.ids.push(result.check.id);
    }
}

/// What `healthy_transport` leaves unmet: it has no JSON Schemas link, and its MCP
/// endpoint answers without asking for a sign-in.
const UNMET_ON_A_HEALTHY_TARGET: [AntecedentToken; 3] = [
    AntecedentToken::SchemasRef,
    AntecedentToken::McpAuthRequired,
    AntecedentToken::McpAuth,
];

/// With no endpoint found, the trail holds one row per well-known card, one each
/// for ARD at its location and at its legacy location and for the API catalog, and two
/// probes of each common path.
fn discovery_trail_len() -> usize {
    MCP_DISCOVERY.well_known.len() + 3 + 2 * MCP_DISCOVERY.common_paths.len()
}

#[test]
fn a_healthy_target_runs_both_waves_into_a_full_scorecard() {
    let transport = healthy_transport();
    let mut progress = Collected::default();
    let mut input = input(transport.clone(), stand_in_handlers());
    input.progress = Some(&mut progress);
    let report = complete(run_web_audit(input));

    let ids: Vec<&str> = report.results.iter().map(|r| r.check.id).collect();
    let registry: Vec<&str> = CHECKS.iter().map(|c| c.id).collect();
    assert_eq!(ids, registry, "results follow registry order");
    assert_eq!(report.scorecard.results.len(), CHECKS.len());
    assert!(report.complete);
    // The stand-in set registers handler kinds and the api-description rule,
    // so retained-document is unported here; the protected-resource rows
    // settle n_a on their antecedent first.
    let bound_unsupported: Vec<&str> = CHECKS
        .iter()
        .filter_map(|c| match (c.handler, c.eval) {
            (HandlerBinding::Unsupported(kind), _) => Some(kind),
            (_, Some(EvalBinding::Unsupported(rule))) => Some(rule),
            _ => None,
        })
        .collect();
    assert!(
        report
            .unported
            .iter()
            .any(|u| u.kind == "retained-document"),
        "{:?}",
        report.unported
    );
    assert!(
        report
            .unported
            .iter()
            .all(|u| u.kind == "retained-document" || bound_unsupported.contains(&u.kind)),
        "{:?}",
        report.unported
    );
    // A kind counts only where its skip is the row: an antecedent or a site type can
    // settle a check bound Unsupported first.
    let reported: BTreeSet<&str> = report.unported.iter().map(|u| u.check_id).collect();
    let skipped: BTreeSet<&str> = report
        .scorecard
        .results
        .iter()
        .filter(|row| row.status == ScorecardStatus::Skip)
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(reported, skipped);
    assert_eq!(report.target_locality, Some(Locality::Public));
    assert_eq!(
        report.scorecard.mcp_endpoint.as_deref(),
        Some("https://example.com/mcp")
    );
    assert_eq!(
        (report.scorecard.summary.pass
            + report.scorecard.summary.n_a
            + report.scorecard.summary.skip) as usize,
        CHECKS.len(),
        "every row passes, is n_a or skips: {:?}",
        report.scorecard.summary
    );
    assert_eq!(
        report.scorecard.summary.skip as usize,
        report.unported.len(),
        "one skip per unported row"
    );
    for result in &report.results {
        assert_eq!(
            result.status == ScorecardStatus::NA,
            UNMET_ON_A_HEALTHY_TARGET.contains(&result.check.antecedent),
            "{}: n_a exactly when its antecedent is unmet",
            result.check.id
        );
    }
    assert_eq!(report.scorecard.score.relative, 100);
    let auth = row(&report, "oauth-protected-resource");
    assert_eq!(auth.status, ScorecardStatus::NA);
    assert_eq!(auth.na_reason, Some(NaReason::AntecedentUnmet));
    assert_eq!(auth.evidence, "MCP endpoint does not challenge for auth");

    // Wave 2 saw the wave-1 derivations.
    assert_eq!(
        raw(&report, "llms-txt-scoped", "scoped_dirs"),
        Some(&json!(["/docs", "/api", "/blog"]))
    );
    assert_eq!(
        raw(&report, "llms-txt-format", "retained"),
        Some(&json!(
            "# X\n- [Guide](/docs/guide.md)\n- [Ref](/api/v1/ref)\n"
        ))
    );
    assert_eq!(
        raw(&report, "json-errors", "retained"),
        Some(&json!("{\"openapi\":\"3.1.0\"}"))
    );
    assert_eq!(
        raw(&report, "mcp-tools-list", "session"),
        Some(&json!("sess-1"))
    );
    assert_eq!(
        raw(&report, "mcp-tools-list", "endpoint"),
        Some(&json!("https://example.com/mcp"))
    );
    assert_eq!(
        raw(&report, "mcp-tools-list", "lane"),
        Some(&json!("Present"))
    );
    assert_eq!(
        raw(&report, "mcp-tools-list", "legacy_advertised"),
        Some(&json!(["tools", "resources"]))
    );
    // Wave 1 ran before any derivation existed.
    assert_eq!(
        raw(&report, "mcp-initialize", "session"),
        Some(&Value::Null)
    );

    // The session handshake went out once, between the waves.
    let notify: Vec<Request> = transport
        .requests()
        .into_iter()
        .filter(|r| {
            r.method == "POST"
                && r.url == "https://example.com/mcp"
                && String::from_utf8_lossy(r.body.as_deref().unwrap_or(&[]))
                    .contains("notifications/initialized")
        })
        .collect();
    assert_eq!(notify.len(), 1);
    assert!(
        notify[0]
            .headers
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("mcp-session-id") && v == "sess-1"),
        "{:?}",
        notify[0].headers
    );

    assert_eq!(
        progress.discovery,
        vec![Some("https://example.com/mcp".to_string())]
    );
    assert_eq!(progress.ids.len(), CHECKS.len());
}

#[test]
fn unmet_antecedents_cascade_and_absent_mays_become_optional() {
    let not_found = || MockResponse::ok(404, &[], b"");
    let mut rules = vec![MockRule::new("GET", BASE).response(html(200))];
    rules.extend(
        MCP_DISCOVERY
            .well_known
            .iter()
            .map(|path| MockRule::new("GET", &site_path(path)).response(not_found())),
    );
    rules.extend(
        MCP_DISCOVERY
            .common_paths
            .iter()
            .map(|path| MockRule::new("POST", &site_path(path)).response(not_found())),
    );
    rules.extend(
        [
            "robots",
            "llms-txt",
            "openapi",
            "oauth-discovery",
            "security-txt",
        ]
        .map(|id| probe_rule(id).response(not_found())),
    );
    let transport = Arc::new(MockTransport::new(rules, html(200)));
    let report = complete(run_web_audit(input(transport, stand_in_handlers())));

    assert_eq!(report.scorecard.mcp_endpoint, None);
    assert_eq!(report.scorecard.mcp_discovery.len(), discovery_trail_len());
    let expect_unmet = |id: &str, evidence: &str| {
        let r = row(&report, id);
        assert_eq!(r.status, ScorecardStatus::NA, "{id}");
        assert_eq!(r.na_reason, Some(NaReason::AntecedentUnmet), "{id}");
        assert_eq!(r.evidence, evidence, "{id}");
    };
    // A SHOULD that is absent stays absent; its dependents are gated.
    assert_eq!(row(&report, "robots").status, ScorecardStatus::Absent);
    expect_unmet("robots-ai-rules", "robots.txt not present");
    expect_unmet("content-signals", "robots.txt not present");
    assert_eq!(row(&report, "llms-txt").status, ScorecardStatus::Absent);
    expect_unmet("llms-txt-format", "root llms.txt not present");
    expect_unmet("llms-txt-scoped", "root llms.txt not present");
    expect_unmet("llms-full-txt", "not a docs/content site");
    // A wave-1 source gated by its own antecedent takes the gate's verdict.
    expect_unmet("openapi", "no API surface detected");
    expect_unmet("json-errors", "no API surface detected");
    expect_unmet("json-schemas", "no JSON Schema references detected");
    expect_unmet("auth-md", "no auth surface detected");
    // Every MCP-gated row carries its own token's line, as on the site.
    let mcp_gated = |c: &&WebCheck| {
        matches!(
            c.antecedent,
            AntecedentToken::McpPresent | AntecedentToken::McpResources | AntecedentToken::McpAuth
        )
    };
    for check in CHECKS.iter().filter(mcp_gated) {
        let line = match check.antecedent {
            AntecedentToken::McpResources => {
                "neither initialize nor server/discover advertises capabilities.resources"
            }
            AntecedentToken::McpAuth => "MCP endpoint does not challenge for auth",
            _ => "no MCP endpoint discovered",
        };
        expect_unmet(check.id, line);
    }
    // An applicable MAY that is absent is optional, not a miss.
    let security = row(&report, "security-txt");
    assert_eq!(security.status, ScorecardStatus::NA);
    assert_eq!(security.na_reason, Some(NaReason::OptionalAbsent));
    // An applicable SHOULD that passed is untouched.
    assert_eq!(row(&report, "sitemap").status, ScorecardStatus::Pass);
    assert!(report.complete);
}

#[test]
fn the_declared_site_type_gates_before_antecedents_and_a_discovered_mcp_overrides_it() {
    let transport = healthy_transport();
    let mut content = input(transport, stand_in_handlers());
    content.site_type = Some(DeclaredSiteType::Content);
    let report = complete(run_web_audit(content));
    let openapi = row(&report, "openapi");
    assert_eq!(openapi.status, ScorecardStatus::NA);
    assert_eq!(openapi.na_reason, Some(NaReason::AntecedentUnmet));
    assert_eq!(openapi.evidence, "not applicable to the declared site type");
    assert_eq!(
        row(&report, "json-schemas").evidence,
        "not applicable to the declared site type"
    );
    // A check typed for MCP applies once an endpoint is discovered.
    assert_eq!(
        row(&report, "oauth-discovery").status,
        ScorecardStatus::Pass
    );
    assert_eq!(row(&report, "mcp-initialize").status, ScorecardStatus::Pass);
    assert_eq!(row(&report, "llms-full-txt").status, ScorecardStatus::Pass);
    assert_eq!(report.scorecard.site_type, Some(DeclaredSiteType::Content));

    let transport = healthy_transport();
    let mut api = input(transport, stand_in_handlers());
    api.site_type = Some(DeclaredSiteType::Api);
    let report = complete(run_web_audit(api));
    assert_eq!(row(&report, "openapi").status, ScorecardStatus::Pass);
    assert_eq!(
        row(&report, "llms-full-txt").evidence,
        "not applicable to the declared site type"
    );
    assert_eq!(
        row(&report, "llms-txt-scoped").evidence,
        "not applicable to the declared site type"
    );
}

#[test]
fn silence_and_edge_errors_are_unreachable_but_any_real_status_audits() {
    let silent = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("connection refused"),
    ));
    match run_web_audit(input(silent, stand_in_handlers())) {
        RunOutcome::Unreachable {
            reason, discovery, ..
        } => {
            assert!(reason.starts_with("https://example.com/ did not answer any probe (no HTTP response from the root fetch or MCP discovery)."), "{reason}");
            assert_eq!(discovery.len(), discovery_trail_len());
            assert_eq!(discovery[0].get("status"), Some(&Value::Null));
        }
        RunOutcome::Complete(_) => panic!("a silent target scored"),
    }

    let edge = Arc::new(MockTransport::new(vec![], MockResponse::ok(530, &[], b"")));
    match run_web_audit(input(edge, stand_in_handlers())) {
        RunOutcome::Unreachable { reason, .. } => {
            assert!(
                reason.contains("every response was a Cloudflare edge error"),
                "{reason}"
            );
        }
        RunOutcome::Complete(_) => panic!("an edge-only target scored"),
    }

    let not_found = Arc::new(MockTransport::new(vec![], MockResponse::ok(404, &[], b"")));
    let report = complete(run_web_audit(input(not_found, stand_in_handlers())));
    assert_eq!(report.results.len(), CHECKS.len());
    assert_eq!(
        row(&report, "agent-friendly-404").status,
        ScorecardStatus::Absent
    );
    let webmcp = row(&report, "webmcp");
    assert_eq!(webmcp.status, ScorecardStatus::NA);
    assert_eq!(webmcp.evidence, "root is not an HTML document");
}

#[test]
fn a_dead_root_degrades_the_per_check_timeout_and_errors_root_dependents() {
    let rules = vec![
        MockRule::new("GET", BASE).response(MockResponse::error("connection refused")),
        MockRule::new("POST", &format!("{BASE}mcp"))
            .body_json_method("initialize")
            .response(json_body(json!({
                "jsonrpc": "2.0", "id": 1, "result": { "serverInfo": { "name": "x" } }
            }))),
        probe_rule("mcp-tools-list").response(json_body(json!({}))),
    ];
    let transport = Arc::new(MockTransport::new(rules, MockResponse::ok(404, &[], b"")));
    let mut input = input(transport.clone(), stand_in_handlers());
    input.per_check_timeout = Duration::from_secs(5);
    let report = complete(run_web_audit(input));
    assert_eq!(
        report.scorecard.mcp_endpoint.as_deref(),
        Some("https://example.com/mcp")
    );

    // The root and its www sibling's root go out together, before the
    // root is known to be dead; every later probe takes the degraded timeout.
    let requests = transport.requests();
    let mut roots: Vec<&str> = requests[..2].iter().map(|r| r.url.as_str()).collect();
    roots.sort_unstable();
    assert_eq!(roots, [BASE, "https://www.example.com/"]);
    assert!(
        requests[..2]
            .iter()
            .all(|r| r.timeout == Duration::from_secs(5))
    );
    assert!(
        requests[2..]
            .iter()
            .all(|r| r.timeout <= DEGRADED_PER_CHECK_TIMEOUT),
        "{:?}",
        requests[2..].iter().map(|r| r.timeout).collect::<Vec<_>>()
    );
    for id in ["agent-friendly-404", "webmcp", "markdown-vary"] {
        let r = row(&report, id);
        assert_eq!(r.status, ScorecardStatus::Error, "{id}");
        assert_eq!(
            r.evidence, "antecedent unresolvable: root fetch failed",
            "{id}"
        );
    }
    assert_eq!(row(&report, "mcp-tools-list").status, ScorecardStatus::Pass);
}

#[test]
fn an_unported_handler_skips_its_rows_by_name_without_failing_the_run() {
    let transport = healthy_transport();
    let report = complete(run_web_audit(input(transport, Arc::new(HandlerSet::new()))));
    assert!(report.complete);
    let robots = row(&report, "robots");
    assert_eq!(robots.status, ScorecardStatus::Skip);
    assert_eq!(
        robots.evidence,
        "handler `http` not yet ported to the local engine"
    );
    assert_eq!(
        row(&report, "mcp-card-legacy-aliases").evidence,
        "handler `legacy-alias-redirects` not yet ported to the local engine"
    );
    assert!(report.unported.contains(&Unported {
        check_id: "robots",
        kind: "http",
    }));
    let skipped = report
        .results
        .iter()
        .filter(|r| r.status == ScorecardStatus::Skip)
        .count();
    assert_eq!(report.unported.len(), skipped);
    // A source that was skipped does not satisfy its dependents.
    assert_eq!(row(&report, "robots-ai-rules").status, ScorecardStatus::NA);
    assert_eq!(report.scorecard.summary.skip as usize, skipped);
}

/// Answers a lookup by how many came before it.
struct Lookups {
    seen: Mutex<usize>,
    answer: fn(usize) -> Result<Vec<IpAddr>, String>,
}

impl Resolver for Lookups {
    fn resolve(&self, _host: &str) -> Result<Vec<IpAddr>, String> {
        let mut seen = self.seen.lock().unwrap();
        *seen += 1;
        (self.answer)(*seen - 1)
    }
}

fn run_with_lookups(
    resolver: Arc<dyn Resolver + Send + Sync>,
) -> (Box<RunReport>, Arc<MockTransport>) {
    let transport = Arc::new(MockTransport::new(vec![], html(200)));
    let fetch = FetchHandle::new(Arc::clone(&transport) as Arc<_>, resolver, UA);
    let mut input = RunInput::new("https://intranet.example/", fetch, stand_in_handlers());
    input.per_check_timeout = Duration::from_secs(2);
    input.per_audit_deadline = Duration::from_secs(20);
    (complete(run_web_audit(input)), transport)
}

#[test]
fn a_lookup_that_answers_late_still_decides_the_dns_gate() {
    let lookups = Arc::new(Lookups {
        seen: Mutex::new(0),
        answer: |seen| match seen {
            0 => Err("temporary failure".to_string()),
            _ => Ok(vec!["10.0.0.5".parse().unwrap()]),
        },
    });
    let (report, _) = run_with_lookups(Arc::new(AuditResolver::new(lookups)));
    assert_eq!(report.target_locality, Some(Locality::Local));
    assert_eq!(row(&report, "dns-aid").evidence, EXTERNAL_DNS_WITHHELD);
}

/// Answers everywhere but on the run's own thread after its first lookup: that
/// thread classes the target for its sibling, then fetches the root and reads the
/// class again, while the discovery reads run on other threads.
struct FailsAfterItsFirstLookupOnItsThread {
    run: thread::ThreadId,
    on_the_run: Mutex<usize>,
}

impl Resolver for FailsAfterItsFirstLookupOnItsThread {
    fn resolve(&self, _host: &str) -> Result<Vec<IpAddr>, String> {
        if thread::current().id() == self.run {
            let mut seen = self.on_the_run.lock().unwrap();
            *seen += 1;
            if *seen >= 2 {
                return Err("temporary failure".to_string());
            }
        }
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }
}

#[test]
fn a_target_whose_class_is_still_unknown_counts_as_not_public() {
    let (report, _) = run_with_lookups(Arc::new(FailsAfterItsFirstLookupOnItsThread {
        run: thread::current().id(),
        on_the_run: Mutex::new(0),
    }));
    assert_eq!(report.target_locality, None);
    assert_eq!(row(&report, "dns-aid").evidence, EXTERNAL_DNS_WITHHELD);
    // The label stays what the locality classifier says: only a class known to
    // be local reads local, as a run the classifier never placed always has.
    assert_eq!(report.scorecard.vantage.network, "public");
}

/// Fails until the run's discovery reads have asked several times.
#[test]
fn a_lookup_that_recovers_during_discovery_decides_the_class() {
    let lookups = Arc::new(Lookups {
        seen: Mutex::new(0),
        answer: |seen| match seen {
            0..=2 => Err("temporary failure".to_string()),
            _ => Ok(vec!["10.0.0.5".parse().unwrap()]),
        },
    });
    let (report, _) = run_with_lookups(Arc::new(AuditResolver::new(lookups)));
    assert_eq!(report.target_locality, Some(Locality::Local));
    assert_eq!(row(&report, "dns-aid").evidence, EXTERNAL_DNS_WITHHELD);
}

#[test]
fn a_handler_that_panics_costs_its_row_and_the_run_finishes() {
    let mut set = HandlerSet::new();
    for kind in HANDLER_KINDS {
        set.register(kind, probe);
    }
    set.register("dns-doh", |_, _| panic!("handler bug"));
    let report = complete(run_web_audit(input(healthy_transport(), Arc::new(set))));
    let dns = row(&report, "dns-aid");
    assert_eq!(dns.status, ScorecardStatus::Error);
    assert_eq!(dns.evidence, "handler error: handler bug");
    assert_eq!(row(&report, "robots").status, ScorecardStatus::Pass);
    assert_eq!(report.results.len(), CHECKS.len());
}

#[test]
fn a_panic_in_the_token_less_pass_ends_the_run_rather_than_reading_as_an_answer() {
    let mut set = HandlerSet::new();
    for kind in HANDLER_KINDS {
        set.register(kind, probe);
    }
    set.register("mcp", |check, ctx| {
        assert!(ctx.fetch.credentialed(), "token-less bug");
        probe(check, ctx)
    });
    let mut input = input(healthy_transport(), Arc::new(set));
    let credential = Credential::bearer("a-token", TokenSource::Env).expect("a usable token");
    input.fetch = input.fetch.with_credential(credential);
    input.token_host = TokenHost::parse("example.com");
    let panic = catch_unwind(AssertUnwindSafe(|| run_web_audit(input)))
        .map(|_| ())
        .expect_err("the panic ends the run");
    assert!(
        panic_message(&*panic).starts_with("token-less bug"),
        "{}",
        panic_message(&*panic)
    );
}

#[test]
fn the_dns_gate_withholds_external_resolvers_for_a_local_target_unless_overridden() {
    let local = "https://127.0.0.1:8080/";
    let run = |external_dns: bool| {
        let transport = Arc::new(MockTransport::new(vec![], html(200)));
        let mut input = RunInput::new(
            local,
            handle(Arc::clone(&transport) as Arc<_>),
            stand_in_handlers(),
        );
        input.per_check_timeout = Duration::from_secs(2);
        input.per_audit_deadline = Duration::from_secs(20);
        input.external_dns = external_dns;
        (complete(run_web_audit(input)), transport)
    };
    let (withheld, transport) = run(false);
    // A local run reaches the target and nothing else: no DNS resolver, no
    // anc.dev, nothing a person auditing their own network did not ask for.
    for request in transport.requests() {
        assert!(
            request.url.starts_with(local),
            "a local run contacted {}",
            request.url
        );
    }
    assert_eq!(withheld.target_locality, Some(Locality::Local));
    assert_eq!(withheld.scorecard.target_url, local);
    let dns = row(&withheld, "dns-aid");
    assert_eq!(dns.status, ScorecardStatus::NA);
    assert_eq!(dns.na_reason, None);
    assert_eq!(dns.evidence, EXTERNAL_DNS_WITHHELD);
    assert_eq!(row(&withheld, "robots").status, ScorecardStatus::Pass);

    let (overridden, transport) = run(true);
    assert_eq!(row(&overridden, "dns-aid").status, ScorecardStatus::Pass);
    // The opposite, so the assertion above is a fact about the gate rather
    // than about a handler that never probes: with the flag the row's
    // handler runs and issues its request. Where that request goes with the
    // real handler is `web_audit_handlers.rs`'s to pin.
    assert!(
        transport
            .requests()
            .iter()
            .any(|r| r.url.ends_with("__probe/dns-aid")),
        "the override must let the DNS handler run"
    );

    let public = complete(run_web_audit(input(
        Arc::new(MockTransport::new(vec![], html(200))),
        stand_in_handlers(),
    )));
    assert_eq!(row(&public, "dns-aid").status, ScorecardStatus::Pass);
}

#[test]
fn the_no_external_dns_flag_withholds_every_resolver_for_any_target() {
    let run = |no_external_dns: bool, url: &str, external_dns: bool| {
        let transport = Arc::new(MockTransport::new(vec![], html(200)));
        let mut input = RunInput::new(
            url,
            handle(Arc::clone(&transport) as Arc<_>),
            Arc::new(default_handlers()),
        );
        input.per_check_timeout = Duration::from_secs(2);
        input.per_audit_deadline = Duration::from_secs(20);
        input.external_dns = external_dns;
        input.no_external_dns = no_external_dns;
        (complete(run_web_audit(input)), transport)
    };
    let queried = |transport: &MockTransport| {
        transport
            .requests()
            .iter()
            .filter(|r| r.url.contains("cloudflare-dns.com") || r.url.contains("dns.google"))
            .count()
    };

    // A public target's name goes to the resolvers by default, which is what
    // makes the withheld run below a fact about the flag.
    let (_, transport) = run(false, BASE, false);
    assert!(
        queried(&transport) > 0,
        "a public target queries a resolver"
    );

    for (url, external_dns) in [
        (BASE, false),
        ("https://127.0.0.1:8080/", false),
        (BASE, true),
    ] {
        let (withheld, transport) = run(true, url, external_dns);
        assert_eq!(queried(&transport), 0, "{url} reached a public resolver");
        let dns = row(&withheld, "dns-aid");
        assert_eq!(dns.status, ScorecardStatus::NA, "{url}");
        assert_eq!(dns.evidence, EXTERNAL_DNS_OPTED_OUT, "{url}");
    }
}

#[test]
fn the_vantage_names_the_network_the_target_sits_on() {
    let vantage = |url: &str| {
        let transport = Arc::new(MockTransport::new(vec![], html(200)));
        let mut input = RunInput::new(url, handle(transport), stand_in_handlers());
        input.per_check_timeout = Duration::from_secs(2);
        input.per_audit_deadline = Duration::from_secs(20);
        let v = complete(run_web_audit(input)).scorecard.vantage;
        (v.network, v.credentialed)
    };
    assert_eq!(
        vantage("https://127.0.0.1:8080/"),
        ("local".to_string(), false)
    );
    assert_eq!(vantage(BASE), ("public".to_string(), false));
}

// Deadline scenarios: a target that answers the root and discovery at once,
// then never finishes another request.

enum Stall {
    /// Hold the request for its whole timeout, then report the timeout.
    HonorTimeout,
    /// Never return; the pool must abandon the worker.
    Forever,
    /// Answer at once and trickle body bytes until the timeout.
    Trickle,
}

/// One request a stalled run sent: its URL, its timeout, and when it went out.
#[derive(Clone)]
struct Sent {
    url: String,
    timeout: Duration,
    issued: Duration,
}

impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path = self.url.rsplit('/').next().unwrap_or(&self.url);
        write!(f, "{path} at {:?} for {:?}", self.issued, self.timeout)
    }
}

/// The stalled run's per-check timeout, `T`.
const STALL_TIMEOUT: Duration = Duration::from_millis(200);

/// The stalled run's per-audit deadline, `2T`, so the deadline's last stretch, where the
/// engine cuts a request's timeout to what is left, is `[T, 2T)`. The root and discovery
/// answer at once, so the first probes go out a few milliseconds in. Each holds its worker
/// for its whole timeout, and neither the transport's sleep nor the engine's timed wait
/// ends early, so no later probe goes out before `T`. One goes out before `2T` unless the
/// first probes started more than `T` in, which leaves about 190 ms of margin. The first
/// wave runs its full timeout and ends before the deadline, so its rows, `llms-txt` among
/// them, end in `error`. The second is the late wave: its timeouts are cut to what is left,
/// and its rows end as deadline skips.
const STALL_DEADLINE: Duration = STALL_TIMEOUT.saturating_mul(2);

struct StallTransport {
    mode: Stall,
    started: Instant,
    seen: Mutex<Vec<Sent>>,
}

struct TrickleBody {
    until: Instant,
}

impl Read for TrickleBody {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let now = Instant::now();
        if now >= self.until || buf.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "body read timed out",
            ));
        }
        thread::sleep(Duration::from_millis(40).min(self.until - now));
        buf[0] = b'x';
        Ok(1)
    }
}

impl Transport for StallTransport {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.seen.lock().unwrap().push(Sent {
            url: request.url.clone(),
            timeout: request.timeout,
            issued: self.started.elapsed(),
        });
        let path = url::Url::parse(&request.url).unwrap().path().to_string();
        if path == "/" {
            return Ok(Response {
                status: 200,
                headers: Headers::from_pairs([("content-type", "text/html")]),
                body: Box::new(Cursor::new(HTML.as_bytes().to_vec())),
            });
        }
        if path.starts_with("/.well-known/")
            || matches!(path.as_str(), "/mcp" | "/sse" | "/message")
        {
            return Ok(Response {
                status: 404,
                headers: Headers::new(),
                body: Box::new(Cursor::new(Vec::new())),
            });
        }
        match self.mode {
            Stall::HonorTimeout => {
                thread::sleep(request.timeout);
                Err(TransportError::Timeout)
            }
            Stall::Forever => loop {
                thread::sleep(Duration::from_secs(3600));
            },
            Stall::Trickle => Ok(Response {
                status: 200,
                headers: Headers::from_pairs([("content-type", "text/html")]),
                body: Box::new(TrickleBody {
                    until: Instant::now() + request.timeout,
                }),
            }),
        }
    }
}

fn run_stalled(mode: Stall) -> (Box<RunReport>, Duration, Vec<Sent>) {
    let started = Instant::now();
    let transport = Arc::new(StallTransport {
        mode,
        started,
        seen: Mutex::new(Vec::new()),
    });
    let mut input = input(transport.clone(), stand_in_handlers());
    input.per_check_timeout = STALL_TIMEOUT;
    input.per_audit_deadline = STALL_DEADLINE;
    let report = complete(run_web_audit(input));
    let elapsed = started.elapsed();
    let seen = transport.seen.lock().unwrap().clone();
    (report, elapsed, seen)
}

/// The deadline scenarios need the root: with the root fetch failed, the root-dependent
/// checks never queue, and no probe reaches the deadline's last stretch.
fn assert_root_answered(report: &RunReport, seen: &[Sent]) {
    let unresolved = report
        .results
        .iter()
        .filter(|r| r.evidence == "antecedent unresolvable: root fetch failed")
        .count();
    assert_eq!(
        unresolved, 0,
        "the stalled site's root fetch failed, so {unresolved} checks never queued and no \
         probe reached the deadline's last stretch: {seen:?}"
    );
}

fn deadline_skips(report: &RunReport) -> usize {
    report
        .results
        .iter()
        .filter(|r| {
            r.status == ScorecardStatus::Skip
                && r.evidence == "skipped: per-audit deadline exceeded"
        })
        .count()
}

#[test]
fn a_tarpit_that_honors_timeouts_ends_inside_the_deadline_with_shortened_late_requests() {
    let (report, elapsed, seen) = run_stalled(Stall::HonorTimeout);
    assert_root_answered(&report, &seen);
    assert!(
        elapsed < STALL_DEADLINE + Duration::from_millis(600),
        "{elapsed:?}"
    );
    assert_eq!(report.results.len(), CHECKS.len());
    assert!(!report.complete);
    assert!(deadline_skips(&report) > 0);
    let probes: Vec<&Sent> = seen.iter().filter(|s| s.url.contains("__probe/")).collect();
    assert!(
        probes.iter().all(|s| s.timeout <= STALL_TIMEOUT),
        "{seen:?}"
    );
    assert!(
        probes.iter().any(|s| s.timeout < STALL_TIMEOUT),
        "no request carried a shortened timeout: {seen:?}"
    );
    assert_eq!(row(&report, "llms-txt").status, ScorecardStatus::Error);
}

#[test]
fn a_tarpit_that_never_returns_is_abandoned_at_the_deadline() {
    let (report, elapsed, seen) = run_stalled(Stall::Forever);
    assert_root_answered(&report, &seen);
    assert!(
        elapsed < STALL_DEADLINE + Duration::from_millis(600),
        "{elapsed:?}"
    );
    assert_eq!(report.results.len(), CHECKS.len());
    assert!(!report.complete);
    // No stalled request ever returned: each caller reported its timeout at
    // its own deadline, and the checks still queued at the audit's deadline
    // were skipped.
    assert!(deadline_skips(&report) >= 9, "{}", deadline_skips(&report));
    let llms_txt = row(&report, "llms-txt");
    assert_eq!(llms_txt.status, ScorecardStatus::Error);
    assert!(
        llms_txt
            .evidence
            .contains("TimeoutError: deadline exceeded"),
        "{}",
        llms_txt.evidence
    );
}

#[test]
fn a_slow_loris_body_ends_inside_the_deadline() {
    let (report, elapsed, seen) = run_stalled(Stall::Trickle);
    assert_root_answered(&report, &seen);
    assert!(
        elapsed < STALL_DEADLINE + Duration::from_millis(600),
        "{elapsed:?}"
    );
    assert_eq!(report.results.len(), CHECKS.len());
    assert!(!report.complete);
    assert!(deadline_skips(&report) > 0);
    let probes: Vec<&Sent> = seen.iter().filter(|s| s.url.contains("__probe/")).collect();
    assert!(
        probes.iter().any(|s| s.timeout < STALL_TIMEOUT),
        "no request carried a shortened timeout: {seen:?}"
    );
    assert_eq!(row(&report, "llms-txt").status, ScorecardStatus::Error);
}

#[test]
fn an_unparseable_target_is_reported_not_panicked() {
    let transport = healthy_transport();
    let mut input = input(transport, stand_in_handlers());
    input.url = "not a url".to_string();
    match run_web_audit(input) {
        RunOutcome::Unreachable {
            reason, discovery, ..
        } => {
            assert_eq!(reason, "blocked: unparseable url: not a url");
            assert!(discovery.is_empty());
        }
        RunOutcome::Complete(_) => panic!("scored an unparseable url"),
    }
}

/// Resolves `example.com` and `www.example.com` to the addresses given, so
/// the target and its sibling can sit in different classes. `None` fails
/// the lookup.
struct SplitResolver {
    apex: Option<&'static str>,
    www: Option<&'static str>,
}

impl Resolver for SplitResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let address = if host == "www.example.com" {
            self.www
        } else {
            self.apex
        };
        address
            .map(|a| vec![a.parse().unwrap()])
            .ok_or_else(|| format!("{host} does not resolve"))
    }
}

const PUBLIC_ADDRESS: &str = "93.184.216.34";
const PRIVATE_ADDRESS: &str = "10.0.0.5";
const WWW: &str = "https://www.example.com/";

fn split_run(resolver: SplitResolver, rules: Vec<MockRule>) -> (RunOutcome, Vec<Request>) {
    split_run_with(Arc::new(resolver), rules)
}

fn split_run_with(
    resolver: Arc<dyn Resolver + Send + Sync>,
    rules: Vec<MockRule>,
) -> (RunOutcome, Vec<Request>) {
    let transport = Arc::new(MockTransport::new(rules, MockResponse::ok(404, &[], b"")));
    let mut input = input(transport.clone(), stand_in_handlers());
    input.fetch = FetchHandle::new(transport.clone(), resolver, UA);
    let outcome = run_web_audit(input);
    (outcome, transport.requests())
}

fn redirect_to(location: &str) -> MockResponse {
    MockResponse::ok(301, &[("location", location)], b"")
}

/// A root that redirects to its sibling folds the pair only when the
/// sibling is of the target's class: a public site cannot move the audit
/// onto a sibling that resolves into the operator's network, and a local
/// one cannot move it out to the internet.
#[test]
fn a_root_redirect_to_a_sibling_of_another_class_keeps_the_audit_on_the_target() {
    for (apex, www) in [
        (PUBLIC_ADDRESS, PRIVATE_ADDRESS),
        (PRIVATE_ADDRESS, PUBLIC_ADDRESS),
    ] {
        let rules = vec![
            MockRule::new("GET", BASE).response(redirect_to(WWW)),
            MockRule::new("GET", WWW).response(html(200)),
        ];
        let resolver = SplitResolver {
            apex: Some(apex),
            www: Some(www),
        };
        let (outcome, requests) = split_run(resolver, rules);
        let reached: Vec<&str> = requests
            .iter()
            .map(|r| r.url.as_str())
            .filter(|u| u.starts_with(WWW))
            .collect();
        assert!(reached.is_empty(), "apex {apex}, www {www}: {reached:?}");
        let report = complete(outcome);
        assert_eq!(report.scorecard.site_hosts, None, "apex {apex}");
        assert_eq!(report.scorecard.target_url, BASE, "apex {apex}");
    }
}

/// The sibling's status-only request goes out only when the sibling is of
/// the target's class, or public when the target's own name does not
/// resolve.
#[test]
fn the_sibling_is_requested_only_in_the_targets_class() {
    for (apex, www, requested) in [
        (Some(PUBLIC_ADDRESS), Some(PRIVATE_ADDRESS), false),
        (Some(PRIVATE_ADDRESS), Some(PUBLIC_ADDRESS), false),
        (Some(PUBLIC_ADDRESS), Some(PUBLIC_ADDRESS), true),
        (Some(PRIVATE_ADDRESS), Some(PRIVATE_ADDRESS), true),
        (None, Some(PUBLIC_ADDRESS), true),
        (None, Some(PRIVATE_ADDRESS), false),
    ] {
        let rules = vec![
            MockRule::new("GET", BASE).response(html(200)),
            MockRule::new("GET", WWW).response(html(200)),
        ];
        let (_, requests) = split_run(SplitResolver { apex, www }, rules);
        let sent = requests.iter().filter(|r| r.url == WWW).count();
        assert_eq!(sent, usize::from(requested), "apex {apex:?}, www {www:?}");
    }
}

/// Resolves both hosts to a public address, holding each `www.` lookup for
/// 400 ms, so the sibling's root request reaches the transport only after a
/// run that does not wait for it has returned. The sibling's thread looks
/// the name up twice, which stays within the run's 2 s sibling wait.
struct SlowSiblingResolver;

impl Resolver for SlowSiblingResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        if host == "www.example.com" {
            thread::sleep(Duration::from_millis(400));
        }
        Ok(vec![PUBLIC_ADDRESS.parse().unwrap()])
    }
}

/// A root that redirects to `http` ends the run unreachable, and the
/// sibling's root request still goes out, as the site's `resolveSite`
/// starts it before awaiting the root.
#[test]
fn a_root_redirect_to_http_still_requests_the_siblings_root() {
    let rules = vec![
        MockRule::new("GET", BASE).response(redirect_to("http://example.com/")),
        MockRule::new("GET", WWW).response(html(200)),
    ];
    let (outcome, requests) = split_run_with(Arc::new(SlowSiblingResolver), rules);
    assert!(
        matches!(outcome, RunOutcome::Unreachable { .. }),
        "the run ends unreachable"
    );
    let urls: Vec<&str> = requests.iter().map(|r| r.url.as_str()).collect();
    assert!(urls.contains(&WWW), "{urls:?}");
}
