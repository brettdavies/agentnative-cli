//! The stateless handlers against the site: every scenario in the vendored
//! conformance corpus replays through the engine with the stateless
//! handler set, and each row the scenario is the subject of must match the
//! site's golden row. The registry's patterns are held to the site's
//! `RegExp` results over the fixed probe table. A handful of behaviors the
//! corpus cannot observe (which requests went out, and what never did)
//! are asserted against the mock transport directly.

#![cfg(feature = "web")]

mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use agentnative::web_audit::engine::discovery_documents::{
    API_CATALOG_DOCUMENT, RetainedDocument, SERVER_CARD_DOCUMENT, card_shape, parse_json_object,
};
use agentnative::web_audit::engine::summary::summarize_evidence;
use agentnative::web_audit::engine::{
    Dispatch, HandlerContext, McpAuthRequired, ProbeOutcome, ProbeStatus, RunOutcome,
};
use agentnative::web_audit::fetch::ProbeResponse;
use agentnative::web_audit::handlers::api_probe_url::{ProbeUrl, derive_api_probe_url};
use agentnative::web_audit::handlers::assert::compiled;
use agentnative::web_audit::handlers::cors_preflight::run_cors_preflight;
use agentnative::web_audit::handlers::default_handlers;
use agentnative::web_audit::handlers::dns_doh::run_dns_doh;
use agentnative::web_audit::handlers::http::{run_http, run_retained_document};
use agentnative::web_audit::handlers::llms_txt_quality::run_llms_txt_quality;
use agentnative::web_audit::handlers::mcp::ops::Era;
use agentnative::web_audit::handlers::protected_resource::run_protected_resource;
use agentnative::web_audit::handlers::server_card::run_server_card;
use agentnative::web_audit::headers::Headers;
use agentnative::web_audit::locality::Locality;
use agentnative::web_audit::mock::{MockResponse, MockRule, MockTransport};
use agentnative::web_audit::registry::check_by_id;
use agentnative::web_audit::scorecard::{NaReason, RowAdvisory};
use agentnative::web_audit::transport::{Request, Response, Transport, TransportError};
use common::corpus::{Golden, corpus_dir, describe, diff_rows, load_cases, replay};
use common::handler_context::{BASE, check, context};
use common::ledger::{ROW, UNREACHABLE, compare_with_ledger, load_ledger};
use serde::Deserialize;
use serde_json::{Value, json};

const MCP: &str = "https://example.com/mcp";

// Corpus replay.

/// Each scenario's subject rows (its `covers`) diverge from the golden
/// exactly where the divergence ledger records a `row:` entry, and an
/// unreachable outcome exactly where it records `unreachable`.
#[test]
fn every_corpus_scenario_reproduces_its_subject_rows_or_is_ledgered() {
    let handlers = Arc::new(default_handlers());
    let ledger = load_ledger();
    let mut actual: BTreeSet<(String, String)> = BTreeSet::new();
    let mut in_scope: BTreeSet<(String, String)> = BTreeSet::new();
    let mut detail: Vec<String> = Vec::new();
    let mut compared = 0usize;
    for case in load_cases() {
        in_scope.insert((case.name.clone(), UNREACHABLE.to_string()));
        let outcome = replay(&case.scenario, Arc::clone(&handlers));
        match (&case.golden, outcome) {
            (Golden::Unreachable(reason), RunOutcome::Unreachable { reason: got, .. }) => {
                compared += 1;
                if reason != &got {
                    actual.insert((case.name.clone(), UNREACHABLE.to_string()));
                }
            }
            (Golden::Unreachable(_), RunOutcome::Complete(_))
            | (Golden::Scorecard(_), RunOutcome::Unreachable { .. }) => {
                actual.insert((case.name.clone(), UNREACHABLE.to_string()));
            }
            (Golden::Scorecard(golden), RunOutcome::Complete(report)) => {
                let ids: Vec<String> = case.scenario.covers.clone();
                compared += ids.len();
                for id in &ids {
                    in_scope.insert((case.name.clone(), format!("{ROW}{id}")));
                }
                let diffs = diff_rows(&report, golden, &ids);
                for d in &diffs {
                    let element = (case.name.clone(), format!("{ROW}{}", d.id));
                    if !ledger.contains_key(&element) {
                        detail.push(format!(
                            "{}:\n{}",
                            case.name,
                            describe(std::slice::from_ref(d))
                        ));
                    }
                    actual.insert(element);
                }
            }
        }
    }
    assert!(compared > 100, "compared only {compared} rows");
    let problems = compare_with_ledger(&actual, &ledger, |e| in_scope.contains(e));
    assert!(
        problems.is_empty(),
        "{} subject-row ledger mismatch(es):\n{}\n{}",
        problems.len(),
        problems.join("\n"),
        detail.join("\n")
    );
}

// Regex parity.

#[derive(Deserialize)]
struct ParityPattern {
    check_id: String,
    field: String,
    pattern: String,
    flags: String,
    results: Vec<bool>,
}

#[derive(Deserialize)]
struct ParityFixture {
    probes: Vec<String>,
    patterns: Vec<ParityPattern>,
}

/// Divergences the translation cannot close, keyed by check id and field
/// and valued by the probes affected. Rust's case-insensitive matching
/// uses Unicode simple folding where a JavaScript `RegExp` without the `u`
/// flag folds ASCII only; the fixture's probe table measures whether any
/// registry pattern reaches that gap.
fn documented_residuals() -> BTreeMap<(String, String), Vec<String>> {
    BTreeMap::new()
}

#[test]
fn every_registry_pattern_agrees_with_the_site_over_the_probe_table() {
    let raw = fs::read_to_string(corpus_dir().join("regex-parity.json")).unwrap();
    let fixture: ParityFixture = serde_json::from_str(&raw).unwrap();
    assert!(!fixture.probes.is_empty());
    let site: BTreeSet<(String, String)> = fixture
        .patterns
        .iter()
        .map(|p| (p.check_id.clone(), p.field.clone()))
        .collect();
    let ours: BTreeSet<(String, String)> = agentnative::web_audit::registry::CHECKS
        .iter()
        .flat_map(|c| {
            c.patterns
                .iter()
                .map(|p| (c.id.to_string(), p.field.to_string()))
        })
        .collect();
    assert_eq!(
        site, ours,
        "the fixture covers exactly the registry's compiled patterns"
    );
    let residuals = documented_residuals();
    let mut mismatches: Vec<String> = Vec::new();
    for pattern in &fixture.patterns {
        let check = check_by_id(&pattern.check_id)
            .unwrap_or_else(|| panic!("fixture names unknown check {}", pattern.check_id));
        let regex = compiled(check, &pattern.field).unwrap_or_else(|| {
            panic!(
                "no compiled pattern for {}.{}",
                pattern.check_id, pattern.field
            )
        });
        assert_eq!(pattern.results.len(), fixture.probes.len());
        assert!(
            pattern.results.contains(&true) && pattern.results.contains(&false),
            "{}.{}: the probe table must hold a text this pattern matches and one it does not",
            pattern.check_id,
            pattern.field
        );
        let allowed = residuals
            .get(&(pattern.check_id.clone(), pattern.field.clone()))
            .cloned()
            .unwrap_or_default();
        for (probe, expected) in fixture.probes.iter().zip(&pattern.results) {
            let actual = regex.is_match(probe);
            if actual != *expected && !allowed.contains(probe) {
                mismatches.push(format!(
                    "{}.{} /{}/{}: probe {probe:?} site={expected} rust={actual}",
                    pattern.check_id, pattern.field, pattern.pattern, pattern.flags
                ));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} pattern/probe pair(s) diverge:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

// Behaviors the corpus cannot observe.

fn html(status: u16, body: &str) -> MockResponse {
    MockResponse::ok(
        status,
        &[("content-type", "text/html; charset=utf-8")],
        body.as_bytes(),
    )
}

fn json_ok(body: Value) -> MockResponse {
    MockResponse::ok(
        200,
        &[("content-type", "application/json")],
        body.to_string().as_bytes(),
    )
}

fn root(body: &str) -> Arc<ProbeResponse> {
    Arc::new(ProbeResponse {
        status: Some(200),
        headers: Headers::from_pairs([("content-type", "text/html; charset=utf-8")]),
        body: body.to_string(),
        error: None,
        elapsed_ms: 0,
        truncated: false,
        refused: None,
    })
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn why(outcome: &ProbeOutcome) -> Vec<String> {
    outcome.evidence[0]
        .get("why")
        .and_then(Value::as_array)
        .map(|w| {
            w.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn retained_document_scores_the_kept_api_catalog_without_a_request() {
    let check = check_by_id("api-catalog").unwrap();
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("unexpected"),
    ));
    let mut ctx = context(transport.clone());
    let none = run_retained_document(check, &ctx);
    assert_eq!(none.status, ProbeStatus::Absent);
    assert_eq!(why(&none), ["discovery kept no api-catalog document"]);

    let kept = |status: u16, body: &str| RetainedDocument {
        url: "https://example.com/.well-known/api-catalog".to_string(),
        response: ProbeResponse {
            status: Some(status),
            headers: Headers::from_pairs([("content-type", "application/linkset+json")]),
            body: body.to_string(),
            error: None,
            elapsed_ms: 0,
            truncated: false,
            refused: None,
        },
        shape: None,
        legacy: false,
        alternate: None,
    };
    ctx.retained_documents = Arc::new(HashMap::from([(
        API_CATALOG_DOCUMENT,
        kept(200, r#"{"linkset":[]}"#),
    )]));
    let pass = run_retained_document(check, &ctx);
    assert_eq!(pass.status, ProbeStatus::Pass);
    assert_eq!(
        pass.evidence[0].get("retained"),
        Some(&Value::from("api-catalog"))
    );
    ctx.retained_documents = Arc::new(HashMap::from([(API_CATALOG_DOCUMENT, kept(200, "{}"))]));
    assert_eq!(
        run_retained_document(check, &ctx).status,
        ProbeStatus::Broken
    );
    ctx.retained_documents = Arc::new(HashMap::from([(API_CATALOG_DOCUMENT, kept(404, ""))]));
    assert_eq!(
        run_retained_document(check, &ctx).status,
        ProbeStatus::Absent
    );
    assert!(transport.requests().is_empty());
}

fn kept_card(url: &str, content_type: &str, body: &str) -> RetainedDocument {
    let response = ProbeResponse {
        status: Some(200),
        headers: Headers::from_pairs([("content-type", content_type)]),
        body: body.to_string(),
        error: None,
        elapsed_ms: 0,
        truncated: false,
        refused: None,
    };
    RetainedDocument {
        url: url.to_string(),
        shape: Some(card_shape(parse_json_object(&response).as_ref())),
        legacy: false,
        alternate: None,
        response,
    }
}

fn with_card(ctx: &mut HandlerContext, card: RetainedDocument) {
    ctx.retained_documents = Arc::new(HashMap::from([(SERVER_CARD_DOCUMENT, card)]));
}

const SEP_2127_CARD: &str = r#"{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"io.example/mcp","description":"Example","version":"1.0.0","remotes":[{"type":"streamable-http","url":"https://example.com/mcp"}]}"#;

/// The card row dispatches to the server-card handler, scores the card
/// discovery kept, and writes the site's evidence line, all without a
/// request of its own.
#[test]
fn the_card_row_scores_the_kept_card_without_a_request() {
    let check = check("mcp-server-card");
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("unexpected"),
    ));
    let handlers = default_handlers();
    let mut ctx = context(transport.clone());
    let row = |ctx: &HandlerContext| match handlers.dispatch(check, ctx) {
        Dispatch::Outcome(outcome) => {
            let line = summarize_evidence(check, &outcome);
            (outcome.status, line)
        }
        Dispatch::Unported(kind) => panic!("the card row is unported: {kind}"),
    };
    assert_eq!(
        row(&ctx),
        (
            ProbeStatus::Absent,
            "discovery found no server card".to_string()
        )
    );
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/mcp/server-card",
            "application/json",
            SEP_2127_CARD,
        ),
    );
    assert_eq!(
        row(&ctx),
        (
            ProbeStatus::Pass,
            "https://example.com/mcp/server-card -> 200".to_string()
        )
    );
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/mcp/server-card",
            "application/json",
            r#"{"description":"x","version":"1","remotes":[{"type":"streamable-http"}]}"#,
        ),
    );
    assert_eq!(
        row(&ctx),
        (
            ProbeStatus::Broken,
            "https://example.com/mcp/server-card -> 200 (missing required fields $schema, name; remotes[0] missing required field url)".to_string()
        )
    );
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/.well-known/mcp/server-card.json",
            "application/json",
            "{not json",
        ),
    );
    assert_eq!(
        row(&ctx),
        (
            ProbeStatus::Broken,
            "https://example.com/.well-known/mcp/server-card.json -> 200 (the card is not a JSON object)".to_string()
        )
    );
    assert!(transport.requests().is_empty());
}

#[test]
fn a_sep_1649_card_passes_with_the_superseded_advisory_and_a_sep_2127_card_without() {
    let check = check("mcp-server-card");
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("unexpected"),
    ));
    let mut ctx = context(transport.clone());
    let legacy = [
        r#"{"name":"x","transport":{"type":"streamable-http","url":"/mcp"}}"#,
        r#"{"serverInfo":{"name":"x","version":"1"}}"#,
    ];
    for body in legacy {
        with_card(
            &mut ctx,
            kept_card(
                "https://example.com/.well-known/mcp.json",
                "application/json",
                body,
            ),
        );
        let outcome = run_server_card(check, &ctx);
        assert_eq!(outcome.status, ProbeStatus::Pass, "{body}");
        assert_eq!(outcome.advisory, Some(RowAdvisory::Superseded), "{body}");
        assert_eq!(outcome.evidence[0]["shape"], "sep-1649", "{body}");
    }
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/mcp/server-card",
            "application/mcp-server-card+json",
            SEP_2127_CARD,
        ),
    );
    let modern = run_server_card(check, &ctx);
    assert_eq!(modern.status, ProbeStatus::Pass);
    assert_eq!(modern.advisory, None);
    assert_eq!(modern.evidence[0]["shape"], "sep-2127");
    // A card of neither shape is held to SEP-2127.
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/mcp/server-card",
            "application/json",
            r#"{"name":7}"#,
        ),
    );
    let neither = run_server_card(check, &ctx);
    assert_eq!(neither.status, ProbeStatus::Broken);
    assert_eq!(
        why(&neither),
        ["missing required fields $schema, description, version; name is not string"]
    );
    let mut cut = kept_card(
        "https://example.com/mcp/server-card",
        "application/json",
        SEP_2127_CARD,
    );
    cut.response.truncated = true;
    with_card(&mut ctx, cut);
    let truncated = run_server_card(check, &ctx);
    assert_eq!(truncated.status, ProbeStatus::Broken);
    assert_eq!(truncated.evidence[0]["truncated"], true);
    assert_eq!(
        why(&truncated),
        [format!(
            "the card was cut at the {} KiB read cap",
            agentnative::web_audit::registry::DOCUMENT_MAX_BODY_BYTES / 1024
        )]
    );
    assert!(transport.requests().is_empty());
}

/// A card can list thousands of remotes, so its row names the first five
/// problems and counts the rest.
#[test]
fn a_card_with_many_bad_remotes_names_five_problems_and_counts_the_rest() {
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("unexpected"),
    ));
    let mut ctx = context(transport);
    let remotes: Vec<Value> = (0..7)
        .map(|i| json!({ "url": format!("https://example.com/mcp-{i}") }))
        .collect();
    let card = json!({
        "$schema": "https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json",
        "name": "io.example/mcp",
        "description": "Example",
        "version": "1.0.0",
        "remotes": remotes,
    });
    with_card(
        &mut ctx,
        kept_card(
            "https://example.com/mcp/server-card",
            "application/json",
            &card.to_string(),
        ),
    );
    let outcome = run_server_card(check("mcp-server-card"), &ctx);
    assert_eq!(outcome.status, ProbeStatus::Broken);
    let named: Vec<String> = (0..5)
        .map(|i| format!("remotes[{i}] missing required field type"))
        .collect();
    assert_eq!(why(&outcome), [format!("{}; and 2 more", named.join("; "))]);
}

fn signed_in(ctx: &mut HandlerContext, servers: Vec<Value>) {
    ctx.mcp_auth = Some(Arc::new(McpAuthRequired {
        endpoint: "https://example.com/mcp".to_string(),
        challenge: None,
        lane: Era::Legacy,
        metadata_url: "https://example.com/.well-known/oauth-protected-resource".to_string(),
        metadata: json!({ "authorization_servers": servers })
            .as_object()
            .cloned()
            .unwrap(),
    }));
}

fn auth_servers_row(servers: Vec<Value>) -> ProbeOutcome {
    let mut ctx = context(Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("unexpected"),
    )));
    signed_in(&mut ctx, servers);
    run_protected_resource(check("mcp-auth-servers"), &ctx)
}

/// The pass row names the first five servers the metadata lists and counts
/// every other one, past the eight the verdict reads too.
#[test]
fn a_passing_auth_server_row_counts_every_listed_server() {
    let servers: Vec<Value> = (0..10)
        .map(|i| json!(format!("https://auth{i}.example.com")))
        .collect();
    let outcome = auth_servers_row(servers);
    assert_eq!(outcome.status, ProbeStatus::Pass);
    assert_eq!(
        why(&outcome),
        [
            "authorization_servers: https://auth0.example.com, https://auth1.example.com, https://auth2.example.com, https://auth3.example.com, https://auth4.example.com, and 5 more"
        ]
    );
}

#[test]
fn an_auth_server_row_names_five_unusable_entries_and_counts_the_rest() {
    let servers: Vec<Value> = (0..7)
        .map(|i| json!(format!("http://auth{i}.example.com")))
        .collect();
    let outcome = auth_servers_row(servers);
    assert_eq!(outcome.status, ProbeStatus::Broken);
    let mut named: Vec<String> = (0..5)
        .map(|i| format!("authorization server http://auth{i}.example.com is not https"))
        .collect();
    named.push("and 2 more".to_string());
    assert_eq!(why(&outcome), named);
}

#[test]
fn http_reuses_the_root_fetch_only_for_a_plain_get_of_the_base() {
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::ok(200, &[("content-type", "text/markdown")], b"# md"),
    ));
    let mut ctx = context(transport.clone());
    ctx.root = Some(root(
        "<html><head><meta name=\"description\" content=\"A site\"></head></html>",
    ));
    let plain = run_http(check("root-meta-description"), &ctx);
    assert_eq!(plain.status, ProbeStatus::Pass, "{:?}", plain.evidence);
    assert!(transport.requests().is_empty(), "the root row re-fetched /");

    let negotiated = run_http(check("accept-markdown"), &ctx);
    assert_eq!(negotiated.status, ProbeStatus::Pass);
    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, BASE);
    assert_eq!(header(&requests[0], "accept"), Some("text/markdown"));
}

/// The `robots` row and the `robots-present` antecedent already establish
/// the document, so a missing directive inside it is an absence. Scoring it
/// broken would rank an ordinary robots.txt below having none.
#[test]
fn http_reads_a_robots_txt_without_ai_rules_or_content_signal_as_both_rows_absent() {
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::ok(
            200,
            &[("content-type", "text/plain")],
            b"User-agent: Googlebot\nDisallow: /private\n\nSitemap: https://example.com/sitemap.xml\n",
        ),
    ));
    let ctx = context(transport);
    let statuses: Vec<(&str, ProbeStatus)> = ["robots-ai-rules", "content-signals"]
        .into_iter()
        .map(|id| (id, run_http(check(id), &ctx).status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("robots-ai-rules", ProbeStatus::Absent),
            ("content-signals", ProbeStatus::Absent),
        ]
    );
}

#[test]
fn http_timeouts_are_broken_only_under_an_explicit_hang_budget() {
    let transport = Arc::new(MockTransport::new(
        vec![],
        MockResponse::error("TimeoutError: deadline exceeded"),
    ));
    let mut ctx = context(transport);
    ctx.mcp_endpoint = Some(MCP.to_string());
    let hang = run_http(check("mcp-get-fast-fail"), &ctx);
    assert_eq!(hang.status, ProbeStatus::Broken);
    let plain = run_http(check("llms-txt"), &ctx);
    assert_eq!(plain.status, ProbeStatus::Error);
    assert_eq!(
        why(&plain),
        ["request failed: TimeoutError: deadline exceeded"]
    );
}

#[test]
fn http_substitutes_the_endpoint_and_settles_na_without_one() {
    let transport = Arc::new(MockTransport::new(vec![], MockResponse::ok(405, &[], b"")));
    let mut ctx = context(transport.clone());
    let without = run_http(check("mcp-get-fast-fail"), &ctx);
    assert_eq!(without.status, ProbeStatus::Na);
    assert_eq!(without.na_reason, None);
    assert_eq!(why(&without), ["no resolvable probe URL"]);
    assert!(transport.requests().is_empty());

    ctx.mcp_endpoint = Some(MCP.to_string());
    let with = run_http(check("mcp-get-fast-fail"), &ctx);
    assert_eq!(with.status, ProbeStatus::Pass);
    assert_eq!(transport.requests()[0].url, MCP);
    assert_eq!(transport.requests()[0].method, "GET");
}

#[test]
fn mcp_get_fast_fail_asks_for_an_event_stream_and_breaks_on_a_document() {
    for (status, content_type, want) in [
        (200, "text/event-stream", ProbeStatus::Pass),
        (200, "text/html; charset=utf-8", ProbeStatus::Broken),
        (200, "text/markdown; charset=utf-8", ProbeStatus::Broken),
        (405, "text/plain", ProbeStatus::Pass),
    ] {
        let transport = Arc::new(MockTransport::new(
            vec![],
            MockResponse::ok(status, &[("content-type", content_type)], b""),
        ));
        let mut ctx = context(transport.clone());
        ctx.mcp_endpoint = Some(MCP.to_string());
        let outcome = run_http(check("mcp-get-fast-fail"), &ctx);
        assert_eq!(
            outcome.status, want,
            "{status} {content_type}: {:?}",
            outcome.evidence
        );
        assert_eq!(
            header(&transport.requests()[0], "accept"),
            Some("text/event-stream")
        );
    }
}

#[test]
fn cors_issues_exactly_the_preflight_and_the_origin_bearing_post_with_the_session() {
    let transport = Arc::new(MockTransport::new(vec![], html(200, "")));
    let mut ctx = context(transport.clone());
    ctx.mcp_endpoint = Some(MCP.to_string());
    ctx.mcp_session_id = Some("sess-1".to_string());
    let outcome = run_cors_preflight(check("mcp-cors-preflight"), &ctx);
    assert_eq!(outcome.status, ProbeStatus::Na);
    assert_eq!(outcome.na_reason, Some(NaReason::PostureConsistent));
    assert_eq!(outcome.evidence[0].get("probe"), Some(&json!("preflight")));

    let requests = transport.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    let preflight = requests
        .iter()
        .find(|r| r.method == "OPTIONS")
        .expect("OPTIONS");
    let post = requests.iter().find(|r| r.method == "POST").expect("POST");
    assert_eq!(preflight.url, MCP);
    assert!(header(preflight, "origin").is_some());
    assert!(header(preflight, "access-control-request-method").is_some());
    assert!(header(preflight, "access-control-request-headers").is_some());
    assert_eq!(header(post, "origin"), header(preflight, "origin"));
    assert_eq!(header(post, "mcp-session-id"), Some("sess-1"));
    assert!(String::from_utf8_lossy(post.body.as_deref().unwrap_or(&[])).contains("tools/list"));

    let actual = run_cors_preflight(check("mcp-cors-actual"), &ctx);
    assert_eq!(actual.evidence[0].get("probe"), Some(&json!("post")));
    assert_eq!(actual.na_reason, Some(NaReason::PostureConsistent));
}

#[test]
fn cors_without_an_endpoint_is_a_reasonless_na_that_probes_nothing() {
    let transport = Arc::new(MockTransport::new(vec![], html(200, "")));
    let ctx = context(transport.clone());
    let outcome = run_cors_preflight(check("mcp-cors-preflight"), &ctx);
    assert_eq!(outcome.status, ProbeStatus::Na);
    assert_eq!(outcome.na_reason, None);
    assert_eq!(why(&outcome), ["no endpoint to preflight"]);
    assert!(transport.requests().is_empty());
}

const RETRY_SHAPED: [(u16, &str); 2] = [(408, "Request Timeout"), (429, "Too Many Requests")];

fn busy(status: u16, headers: &[(&str, &str)]) -> MockResponse {
    let mut all = vec![("retry-after", "30")];
    all.extend_from_slice(headers);
    MockResponse::ok(status, &all, b"slow down")
}

const ACAO: [(&str, &str); 1] = [("access-control-allow-origin", "*")];

fn preflight_acao(status: u16) -> MockResponse {
    MockResponse::ok(status, &ACAO, b"")
}

fn bare() -> MockResponse {
    MockResponse::ok(200, &[], b"")
}

/// Classify one surface of the pair from these two answers.
fn classify(surface: &str, preflight: MockResponse, post: MockResponse) -> ProbeOutcome {
    let transport = Arc::new(MockTransport::new(
        vec![
            MockRule::new("OPTIONS", MCP).response(preflight),
            MockRule::new("POST", MCP).response(post),
        ],
        MockResponse::error("unmatched"),
    ));
    let mut ctx = context(transport);
    ctx.mcp_endpoint = Some(MCP.to_string());
    let id = if surface == "preflight" {
        "mcp-cors-preflight"
    } else {
        "mcp-cors-actual"
    };
    run_cors_preflight(check(id), &ctx)
}

#[test]
fn http_reads_a_retry_shaped_answer_on_the_mcp_endpoint_as_an_operational_error() {
    for (status, reason) in RETRY_SHAPED {
        let transport = Arc::new(MockTransport::new(vec![], busy(status, &[])));
        let mut ctx = context(transport);
        ctx.mcp_endpoint = Some(MCP.to_string());
        let outcome = run_http(check("mcp-get-fast-fail"), &ctx);
        assert_eq!(
            format!("{status}:{:?}", outcome.status),
            format!("{status}:{:?}", ProbeStatus::Error)
        );
        assert_eq!(
            why(&outcome),
            [format!(
                "the target answered HTTP {status} {reason}; not scored"
            )]
        );
        assert_eq!(outcome.evidence[0].get("ok"), Some(&json!(false)));

        // A document off the MCP endpoint keeps its own classification.
        let off = run_http(check("llms-txt"), &ctx);
        assert_eq!(
            format!("{status}:{:?}", off.status),
            format!("{status}:{:?}", ProbeStatus::Broken)
        );
    }
}

#[test]
fn cors_leaves_a_row_unscored_when_its_own_probe_is_retry_shaped_whatever_headers_ride_it() {
    for (status, reason) in RETRY_SHAPED {
        let line = [format!(
            "the target answered HTTP {status} {reason}; not scored"
        )];
        for preflight in [busy(status, &[]), busy(status, &ACAO)] {
            let pre = classify("preflight", preflight, MockResponse::ok(200, &ACAO, b""));
            assert_eq!(
                format!("{status}:{:?}", pre.status),
                format!("{status}:{:?}", ProbeStatus::Error)
            );
            assert_eq!(why(&pre), line);
        }
        for post in [busy(status, &[]), busy(status, &ACAO)] {
            let act = classify("actual", preflight_acao(204), post);
            assert_eq!(
                format!("{status}:{:?}", act.status),
                format!("{status}:{:?}", ProbeStatus::Error)
            );
            assert_eq!(why(&act), line);
        }
    }
}

#[test]
fn cors_a_retry_shaped_sibling_cannot_settle_a_row_without_its_own_allow_origin() {
    for (status, reason) in RETRY_SHAPED {
        assert_eq!(
            classify("preflight", preflight_acao(204), busy(status, &[])).status,
            ProbeStatus::Pass
        );
        assert_eq!(
            classify("preflight", preflight_acao(500), busy(status, &[])).status,
            ProbeStatus::Broken
        );
        assert_eq!(
            classify(
                "actual",
                busy(status, &[]),
                MockResponse::ok(200, &ACAO, b"")
            )
            .status,
            ProbeStatus::Pass
        );

        // A busy answer's headers describe the load, not the posture.
        for sibling in [busy(status, &[]), busy(status, &ACAO)] {
            let pre = classify("preflight", bare(), sibling.clone());
            assert_eq!(
                format!("{status}:{:?}", pre.status),
                format!("{status}:{:?}", ProbeStatus::Error)
            );
            assert_eq!(pre.na_reason, None);
            assert_eq!(
                why(&pre),
                [format!(
                    "the POST probe answered HTTP {status} {reason}, so the no-CORS posture cannot be confirmed"
                )]
            );
            let act = classify("actual", sibling, bare());
            assert_eq!(
                format!("{status}:{:?}", act.status),
                format!("{status}:{:?}", ProbeStatus::Error)
            );
            assert_eq!(act.na_reason, None);
            assert_eq!(
                why(&act),
                [format!(
                    "the preflight probe answered HTTP {status} {reason}, so the no-CORS posture cannot be confirmed"
                )]
            );
        }
    }
}

#[test]
fn dns_queries_encode_the_record_name_and_fall_back_per_resolver() {
    let google = "https://dns.google/resolve?name=_index._agents.example.com&type=SVCB";
    let transport = Arc::new(MockTransport::new(
        vec![
            MockRule::new(
                "GET",
                "https://cloudflare-dns.com/dns-query?name=_index._agents.example.com&type=SVCB",
            )
            .response(MockResponse::error("TypeError: connection refused")),
            MockRule::new("GET", google).response(json_ok(json!({ "Status": 0, "Answer": [{}] }))),
        ],
        json_ok(json!({ "Status": 3 })),
    ));
    let ctx = context(transport.clone());
    let outcome = run_dns_doh(check("dns-aid"), &ctx);
    assert_eq!(outcome.status, ProbeStatus::Pass, "{:?}", outcome.evidence);
    assert_eq!(
        outcome.evidence[0],
        json!({
            "name": "_index._agents.example.com",
            "resolver": "https://dns.google/resolve",
            "dns_status": 0,
            "answers": 1
        })
        .as_object()
        .cloned()
        .unwrap()
    );
    let requests = transport.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].url, google);
    assert_eq!(header(&requests[0], "accept"), Some("application/dns-json"));
}

#[test]
fn nested_probes_never_cross_the_target_class() {
    let transport = Arc::new(MockTransport::new(vec![], html(200, "ok")));
    let mut local = context(transport.clone());
    local.base = "http://127.0.0.1:8080/".to_string();
    local.host = "127.0.0.1".to_string();
    local.target_locality = Some(Locality::Local);
    local.retained_bodies = Arc::new(HashMap::from([(
        "llms-txt".to_string(),
        "# X\n- [Docs](https://docs.example.com/guide)\n".to_string(),
    )]));
    let outcome = run_llms_txt_quality(check("llms-txt-links"), &local);
    assert_eq!(outcome.status, ProbeStatus::Absent);
    assert_eq!(
        outcome.evidence[0].get("blocked"),
        Some(&json!(
            "blocked: docs.example.com is a public host outside the local target"
        ))
    );
    assert!(transport.requests().is_empty(), "a local run egressed");

    let mut public = context(transport.clone());
    public.retained_bodies = Arc::new(HashMap::from([(
        "llms-txt".to_string(),
        "# X\n- [Admin](http://10.0.0.5/admin)\n".to_string(),
    )]));
    let outcome = run_llms_txt_quality(check("llms-txt-links"), &public);
    assert_eq!(
        outcome.evidence[0].get("blocked"),
        Some(&json!(
            "blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8"
        ))
    );
    assert!(
        transport.requests().is_empty(),
        "a public run probed a private host"
    );
}

/// A transport that takes a fixed time to answer.
struct Slow {
    inner: MockTransport,
    delay: Duration,
}

impl Transport for Slow {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        thread::sleep(self.delay);
        self.inner.send(request)
    }
}

#[test]
fn a_nested_probe_budget_that_runs_out_marks_the_row_incomplete() {
    let transport = Arc::new(Slow {
        inner: MockTransport::new(vec![], html(200, "ok")),
        delay: Duration::from_millis(30),
    });
    let mut ctx = context(transport);
    ctx.default_timeout = Duration::from_millis(40);
    ctx.retained_bodies = Arc::new(HashMap::from([(
        "llms-txt".to_string(),
        "- [a](/a)\n- [b](/b)\n- [c](/c)\n".to_string(),
    )]));
    let outcome = run_llms_txt_quality(check("llms-txt-links"), &ctx);
    assert!(outcome.incomplete, "{:?}", outcome.evidence);
    assert_eq!(outcome.status, ProbeStatus::Error);
    let last = outcome.evidence.last().unwrap();
    assert_eq!(
        last.get("why"),
        Some(&json!(["nested-probe budget exhausted"]))
    );
    assert!(outcome.evidence.len() < 4);
}

#[test]
fn the_api_probe_url_prefers_a_documented_client_error_then_any_safe_get() {
    let ctx = context(Arc::new(MockTransport::new(vec![], html(404, ""))));
    let allowed = |url: &str| ctx.validate_nested(url).is_ok();
    let derive = |body: &str| derive_api_probe_url(body, &ctx.base, &allowed, &[]);
    let probe = |url: &str, source| ProbeUrl {
        url: url.to_string(),
        source,
    };
    let spec = json!({
        "paths": {
            "/users": { "post": { "responses": { "404": {} } }, "get": { "responses": { "200": {} } } },
            "/users/{id}": { "get": { "responses": { "200": {}, "404": {} } } }
        }
    })
    .to_string();
    assert_eq!(
        derive(&spec),
        probe(
            "https://example.com/users/anc-web-audit-no-such",
            "openapi-4xx"
        )
    );
    let no_4xx = json!({ "paths": { "/things": { "get": {} } } }).to_string();
    assert_eq!(
        derive(&no_4xx),
        probe("https://example.com/things", "openapi-get")
    );
    let fallback = probe("https://example.com/anc-web-audit-no-such-api", "fallback");
    assert_eq!(derive(""), fallback);
    assert_eq!(derive("not json"), fallback);
    assert_eq!(derive("[1,2]"), fallback);
    let no_safe = json!({ "paths": { "/x": { "delete": {} } } }).to_string();
    assert_eq!(derive(&no_safe), fallback);
}

#[test]
fn the_sign_in_row_reads_each_site_reserved_range_as_a_private_host() {
    let check = check("mcp-auth-servers");
    let mut ctx = context(Arc::new(MockTransport::new(vec![], html(404, ""))));
    let auth = |endpoint: &str, server: &str| {
        let metadata = json!({ "authorization_servers": [server] });
        Arc::new(McpAuthRequired {
            endpoint: endpoint.to_string(),
            challenge: None,
            lane: Era::Modern,
            metadata_url: format!("{BASE}.well-known/oauth-protected-resource"),
            metadata: metadata.as_object().unwrap().clone(),
        })
    };
    for ip in [
        "168.63.129.16",
        "192.0.0.8",
        "192.0.2.1",
        "192.88.99.1",
        "198.19.255.255",
        "198.51.100.7",
        "203.0.113.9",
        "239.255.255.250",
        "255.255.255.255",
    ] {
        let server = format!("https://{ip}/oauth");
        ctx.mcp_auth = Some(auth(&format!("{BASE}mcp"), &server));
        let outcome = run_protected_resource(check, &ctx);
        assert_eq!(outcome.status, ProbeStatus::Broken, "{ip}");
        assert_eq!(
            outcome.evidence[0].get("why"),
            Some(&json!([format!(
                "authorization server {server} names a private or reserved host"
            )])),
            "{ip}"
        );
        ctx.mcp_auth = Some(auth(&format!("https://{ip}/mcp"), "https://10.0.0.1/oauth"));
        let outcome = run_protected_resource(check, &ctx);
        assert_eq!(outcome.status, ProbeStatus::Pass, "an endpoint on {ip}");
    }
}
