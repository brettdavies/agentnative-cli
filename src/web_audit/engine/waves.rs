//! The run: root fetch, discovery, the reachability gate, wave 1 over the
//! antecedent-source checks, the antecedent context, wave 2 over the rest,
//! and scorecard assembly. A mirror of the site's `runWebAudit`.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::panics::describe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use url::Url;

use super::antecedents::{self, AntecedentContext, Resolution};
use super::api_catalog::catalog_anchors;
use super::api_targets::api_targets;
use super::discovery::{DiscoveryResult, read_discovery_documents};
use super::discovery_documents::API_CATALOG_DOCUMENT;
use super::endpoint_of_record::{Settle, settle_endpoint_of_record};
use super::follow_trail::host_of;
use super::handlers::{Dispatch, HandlerSet};
use super::mcp_wire::{
    advertised_capabilities, modern_lane_from, notify_mcp_initialized, session_id_from,
};
use super::pool::run_bounded;
use super::retained::enumerate_scoped_dirs;
use super::sign_in::{DirectSource, SignInResolver, is_wire_probe, settle_mcp_auth};
use super::site_pair::{ResolveSite, resolve_site};
use super::summary::summarize_evidence;
use super::types::{FetchHandle, HandlerContext, McpLaneEvidence, ProbeOutcome, why_item};
use crate::web_audit::fetch::memo::RequestMemo;
use crate::web_audit::fetch::{NO_PLAINTEXT_REQUEST, ProbeResponse, Refusal};
use crate::web_audit::handlers::api_description::api_description_bodies;
use crate::web_audit::handlers::api_hygiene::HostProbes;
use crate::web_audit::handlers::mcp::ops::McpOp;
use crate::web_audit::handlers::mcp::sign_in::sign_in_required_outcome;
use crate::web_audit::locality::Locality;
use crate::web_audit::registry::{
    ALTERNATIVES, CATEGORIES, CATEGORY_ORDER, CHECKS, HandlerBinding, MCP_DISCOVERY, WebCheck,
    WebCheckKeyword,
};
use crate::web_audit::score::ScoreConfig;
use crate::web_audit::scorecard::{
    DeclaredSiteType, EngineResult, EvidenceItem, NaReason, ScorecardMeta, ScorecardStatus,
    WebScorecard, WebVantage, build_web_scorecard,
};
use crate::web_audit::token_host::{TokenHost, TokenNotSent, token_not_sent};

/// Worker threads per wave.
pub use crate::web_audit::registry::DEFAULT_CONCURRENCY;
/// Wall-clock budget for the whole run.
pub use crate::web_audit::registry::DEFAULT_PER_AUDIT_DEADLINE;
/// Per-request timeout when the root answered.
pub use crate::web_audit::registry::DEFAULT_PER_CHECK_TIMEOUT;
/// Per-request timeout once the root fetch has failed at the network level.
pub use crate::web_audit::registry::DEGRADED_PER_CHECK_TIMEOUT;

/// The evidence line on a DNS row the locality gate withheld.
pub const EXTERNAL_DNS_WITHHELD: &str = "needs public DNS: verified on anc.dev";

/// The evidence of a row `--no-external-dns` withheld. A public target can land
/// here, so the local gate's reason would read false.
pub const EXTERNAL_DNS_OPTED_OUT: &str =
    "withheld by --no-external-dns: no DNS-over-HTTPS resolver was queried";

/// Receives results as the run finalizes them.
pub trait ProgressSink {
    /// Discovery finished.
    fn discovery(&mut self, _endpoint: Option<&str>) {}
    /// One row finalized.
    fn result(&mut self, _result: &EngineResult) {}
}

/// Everything a run needs.
pub struct RunInput<'a> {
    /// The target URL.
    pub url: String,
    /// The declared site type; `None` runs everything.
    pub site_type: Option<DeclaredSiteType>,
    /// The spec version to record on the scorecard.
    pub spec_version: String,
    /// Worker threads per wave.
    pub concurrency: usize,
    /// Per-request timeout while the root answered.
    pub per_check_timeout: Duration,
    /// Wall-clock budget for the whole run.
    pub per_audit_deadline: Duration,
    /// Let checks that query external DNS resolvers run against a local target.
    pub external_dns: bool,
    /// Withhold checks that query external DNS resolvers for any target. An
    /// internal host on a routable address classifies as public, and its name
    /// cannot be recalled once a resolver has it.
    pub no_external_dns: bool,
    /// Follow the off-origin hosts the site declares.
    pub follow_declarations: bool,
    /// The URL host the run's token belongs to. With none named, the token is
    /// never sent.
    pub token_host: Option<TokenHost>,
    /// The run's transport, resolver and identity.
    pub fetch: FetchHandle,
    /// The probe handlers.
    pub handlers: Arc<HandlerSet>,
    /// Where finalized rows go as they land.
    pub progress: Option<&'a mut dyn ProgressSink>,
}

impl std::fmt::Debug for RunInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunInput")
            .field("url", &self.url)
            .field("site_type", &self.site_type)
            .field("spec_version", &self.spec_version)
            .field("concurrency", &self.concurrency)
            .field("per_check_timeout", &self.per_check_timeout)
            .field("per_audit_deadline", &self.per_audit_deadline)
            .field("external_dns", &self.external_dns)
            .field("no_external_dns", &self.no_external_dns)
            .field("follow_declarations", &self.follow_declarations)
            .field("token_host", &self.token_host)
            .field("handlers", &self.handlers)
            .finish_non_exhaustive()
    }
}

impl<'a> RunInput<'a> {
    /// A run with the site's defaults.
    pub fn new(url: &str, fetch: FetchHandle, handlers: Arc<HandlerSet>) -> Self {
        RunInput {
            url: url.to_string(),
            site_type: None,
            spec_version: String::new(),
            concurrency: DEFAULT_CONCURRENCY,
            per_check_timeout: DEFAULT_PER_CHECK_TIMEOUT,
            per_audit_deadline: DEFAULT_PER_AUDIT_DEADLINE,
            external_dns: false,
            no_external_dns: false,
            follow_declarations: true,
            token_host: None,
            fetch,
            handlers,
            progress: None,
        }
    }
}

/// A check whose handler kind or eval rule the engine has not ported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unported {
    /// The check id.
    pub check_id: &'static str,
    /// The unported kind or rule.
    pub kind: &'static str,
}

/// A completed run.
#[derive(Debug)]
pub struct RunReport {
    /// The scorecard.
    pub scorecard: WebScorecard,
    /// Every finalized row, in registry order.
    pub results: Vec<EngineResult>,
    /// The run finished inside its budget with no handler cut short.
    pub complete: bool,
    /// Rows skipped because their handler is not ported.
    pub unported: Vec<Unported>,
    /// The target's locality class, when it could be classified.
    pub target_locality: Option<Locality>,
    /// The discovery trail.
    pub discovery: DiscoveryResult,
    /// Why the run kept the token it held, when it did.
    pub token_not_sent: Option<TokenNotSent>,
}

/// How a run ended.
#[derive(Debug)]
pub enum RunOutcome {
    /// Nothing from the target answered, so there is nothing to score.
    Unreachable {
        /// The site's wording for why.
        reason: String,
        /// The discovery trail.
        discovery: Vec<EvidenceItem>,
        /// Why the root fetch produced no response, in the transport's
        /// words: the line that tells a refused connection from a rejected
        /// certificate chain.
        root_error: Option<String>,
        /// The target's `www.` or bare sibling, as `host[:port]`, when it
        /// answered and the target did not.
        sibling: Option<String>,
    },
    /// The run scored.
    Complete(Box<RunReport>),
}

struct Base {
    scheme: String,
    host: String,
    domain: String,
}

fn normalize_base(raw: &str) -> Option<Base> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.to_string();
    let domain = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.clone(),
    };
    Some(Base {
        scheme: url.scheme().to_string(),
        host,
        domain,
    })
}

// Cloudflare answers on the origin's behalf with these when the origin never
// spoke: 52x for connection and timeout failures, 530 when the host does not
// resolve. They carry the auditor's edge, not the target.
pub(crate) fn is_edge_error_status(status: Option<u16>) -> bool {
    matches!(status, Some(530) | Some(520..=527))
}

fn to_result(check: &'static WebCheck, outcome: ProbeOutcome) -> EngineResult {
    EngineResult {
        check,
        status: outcome.status.to_scorecard(),
        na_reason: outcome.na_reason,
        unprobed: outcome.unprobed,
        advisory: outcome.advisory,
        evidence: summarize_evidence(check, &outcome),
        raw_evidence: outcome.evidence,
    }
}

fn na_result(check: &'static WebCheck, reason: NaReason, evidence: &str) -> EngineResult {
    EngineResult {
        check,
        status: ScorecardStatus::NA,
        na_reason: Some(reason),
        unprobed: false,
        advisory: None,
        evidence: evidence.to_string(),
        raw_evidence: vec![why_item(evidence)],
    }
}

/// An `n_a` row that reads as the host it could not be evaluated at
/// rather than the audited one.
fn na_at_host(mut result: EngineResult, host: Option<String>) -> EngineResult {
    if let Some(host) = host {
        for item in &mut result.raw_evidence {
            item.insert("host".to_string(), serde_json::Value::String(host.clone()));
        }
    }
    result
}

fn error_result(check: &'static WebCheck, message: &str) -> EngineResult {
    let mut item = EvidenceItem::new();
    item.insert(
        "error".to_string(),
        serde_json::Value::String(message.to_string()),
    );
    EngineResult {
        check,
        status: ScorecardStatus::Error,
        na_reason: None,
        unprobed: false,
        advisory: None,
        evidence: message.to_string(),
        raw_evidence: vec![item],
    }
}

fn skip_result(check: &'static WebCheck, why: &str, evidence: &str) -> EngineResult {
    EngineResult {
        check,
        status: ScorecardStatus::Skip,
        na_reason: None,
        unprobed: false,
        advisory: None,
        evidence: evidence.to_string(),
        raw_evidence: vec![why_item(why)],
    }
}

fn deadline_skip(check: &'static WebCheck) -> EngineResult {
    skip_result(
        check,
        "per-audit deadline exceeded",
        "skipped: per-audit deadline exceeded",
    )
}

fn unported_skip(check: &'static WebCheck, kind: &str) -> EngineResult {
    let why = format!("handler `{kind}` not yet ported to the local engine");
    skip_result(check, &why, &why)
}

/// An applicable MAY that is simply absent is optional, not a miss.
fn finalize_optional(check: &WebCheck, mut result: EngineResult) -> EngineResult {
    if check.keyword == WebCheckKeyword::May && result.status == ScorecardStatus::Absent {
        result.status = ScorecardStatus::NA;
        result.na_reason = Some(NaReason::OptionalAbsent);
    }
    result
}

/// The wave-1 wire probes asked again by a client without the run's
/// token, and whether that cut the run short. A credentialed run's own
/// handshakes say only what its token opened, so whether the endpoint
/// requires sign-in is read from these, as the public engine reads its own.
fn ask_without_token(
    wave1: &[&'static WebCheck],
    ctx: &HandlerContext,
    input: &RunInput<'_>,
    deadline: Instant,
    doh_withheld: Option<&'static str>,
) -> (HashMap<String, ProbeOutcome>, bool) {
    let wire = wave1
        .iter()
        .copied()
        .filter(|c| is_wire_probe(c.id))
        .collect();
    let mut incomplete = false;
    let mut asked = HashMap::new();
    for probed in run_wave(
        wire,
        ctx,
        &input.handlers,
        input.concurrency,
        deadline,
        doh_withheld,
    ) {
        incomplete |= probed.incomplete;
        // These answers have no row of their own to carry a panic, and an empty
        // one would read as the endpoint having said nothing.
        if let Some(message) = probed.panicked {
            std::panic::resume_unwind(Box::new(message));
        }
        if let Some(outcome) = probed.outcome {
            asked.insert(probed.check.id.to_string(), outcome);
        }
    }
    (asked, incomplete)
}

struct Probed {
    check: &'static WebCheck,
    outcome: Option<ProbeOutcome>,
    result: EngineResult,
    incomplete: bool,
    unported: Option<&'static str>,
    panicked: Option<String>,
}

fn probe_one(
    check: &'static WebCheck,
    ctx: &HandlerContext,
    handlers: &HandlerSet,
    deadline: Instant,
    doh_withheld: Option<&'static str>,
) -> Probed {
    let done = |result: EngineResult, incomplete: bool| Probed {
        check,
        outcome: None,
        result,
        incomplete,
        unported: None,
        panicked: None,
    };
    if Instant::now() >= deadline {
        return done(deadline_skip(check), true);
    }
    if check.handler == HandlerBinding::DnsDoh
        && let Some(reason) = doh_withheld
    {
        return done(
            EngineResult {
                check,
                status: ScorecardStatus::NA,
                na_reason: None,
                unprobed: false,
                advisory: None,
                evidence: reason.to_string(),
                raw_evidence: vec![why_item(reason)],
            },
            false,
        );
    }
    let dispatched = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "panic-probe")]
        crate::panics::probe(check.id);
        match handlers.dispatch(check, ctx) {
            Dispatch::Outcome(outcome) => Probed {
                check,
                incomplete: outcome.incomplete || Instant::now() >= deadline,
                result: to_result(check, outcome.clone()),
                outcome: Some(outcome),
                unported: None,
                panicked: None,
            },
            Dispatch::Unported(kind) => Probed {
                check,
                outcome: None,
                result: unported_skip(check, kind),
                incomplete: false,
                unported: Some(kind),
                panicked: None,
            },
        }
    }));
    dispatched.unwrap_or_else(|panic| {
        let message = describe(&*panic);
        let result = error_result(check, &format!("handler error: {message}"));
        Probed {
            panicked: Some(message),
            ..done(result, false)
        }
    })
}

fn run_wave(
    checks: Vec<&'static WebCheck>,
    ctx: &HandlerContext,
    handlers: &Arc<HandlerSet>,
    concurrency: usize,
    deadline: Instant,
    doh_withheld: Option<&'static str>,
) -> Vec<Probed> {
    let job_ctx = ctx.clone();
    let job_handlers = Arc::clone(handlers);
    let returned = run_bounded(checks.clone(), concurrency, deadline, move |check| {
        probe_one(check, &job_ctx, &job_handlers, deadline, doh_withheld)
    });
    checks
        .into_iter()
        .zip(returned)
        .map(|(check, probed)| {
            probed.unwrap_or_else(|| Probed {
                check,
                outcome: None,
                result: deadline_skip(check),
                incomplete: true,
                unported: None,
                panicked: None,
            })
        })
        .collect()
}

struct CloseOnDrop(RequestMemo);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Run the audit.
pub fn run_web_audit(mut input: RunInput<'_>) -> RunOutcome {
    let Some(requested) = normalize_base(&input.url) else {
        return RunOutcome::Unreachable {
            reason: format!("blocked: unparseable url: {}", input.url),
            discovery: Vec::new(),
            root_error: None,
            sibling: None,
        };
    };
    let deadline = Instant::now() + input.per_audit_deadline;
    // One memo per audit, closed on every way out of the run, so each
    // distinct request goes out once and nothing it holds outlives the run.
    let memo = RequestMemo::new();
    let _close_memo = CloseOnDrop(memo.clone());
    input.fetch = input.fetch.with_memo(memo);
    // The class the sibling is held to. The audit's own class is read again once
    // the root and the document reads settle, so a lookup that answers late still
    // decides it.
    let requested_locality = input.fetch.classify(&requested.host).ok();

    // The single canonical root fetch every root-HTML check and several
    // antecedents read. It runs before discovery because it doubles as the
    // reachability probe: a network-dead root drops every later probe to
    // the degraded timeout so a tarpitting target cannot spend the whole
    // deadline on a handful of fetches. The pair resolution rides on it:
    // the audited host's first hop and its sibling's root decide which
    // origin the checks probe.
    let site = resolve_site(&ResolveSite {
        fetch: &input.fetch,
        scheme: &requested.scheme,
        domain: &requested.domain,
        timeout: input.per_check_timeout,
        sibling_wait: DEGRADED_PER_CHECK_TIMEOUT,
        target_locality: requested_locality,
    });
    if let Some(hosts) = &site.site_hosts {
        let origins = hosts.iter().map(|h| format!("https://{h}")).collect();
        input.fetch = input.fetch.with_site_origins(origins);
    }
    let root_resp = site.root;
    let base = site.base;
    // A root that is not https, or that redirects to http, ends the run
    // before discovery: nothing it serves is readable without a plaintext
    // request, and the site engine ends the same way.
    if root_resp.refused == Some(Refusal::InsecureScheme) {
        let how = if root_resp.status.is_none() {
            "is not https"
        } else {
            "redirects to http"
        };
        return RunOutcome::Unreachable {
            reason: format!("{} {how}, and {NO_PLAINTEXT_REQUEST}.", site.requested_base),
            discovery: Vec::new(),
            root_error: root_resp.error,
            sibling: None,
        };
    }
    let domain = site.name;
    let host = match &site.site_hosts {
        Some(_) => Url::parse(&format!("https://{domain}/"))
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| requested.host.clone()),
        None => requested.host.clone(),
    };
    let root: Option<Arc<ProbeResponse>> = root_resp.status.map(|_| Arc::new(root_resp.clone()));
    let per_check_timeout = if root.is_none() {
        input.per_check_timeout.min(DEGRADED_PER_CHECK_TIMEOUT)
    } else {
        input.per_check_timeout
    };

    let documents = read_discovery_documents(
        &input.fetch,
        &base,
        &MCP_DISCOVERY,
        per_check_timeout,
        deadline,
    );
    // The class is read once the root and the document reads have settled, so a
    // lookup that answers late still decides it. A class still unknown counts as
    // not public: the DNS gate keeps the target's name from public resolvers rather
    // than guess. `--no-external-dns` keeps it from them for any target.
    let target_locality = input.fetch.classify(&host).ok();
    let doh_withheld = if input.no_external_dns {
        Some(EXTERNAL_DNS_OPTED_OUT)
    } else if target_locality != Some(Locality::Public) && !input.external_dns {
        Some(EXTERNAL_DNS_WITHHELD)
    } else {
        None
    };
    let root_from_target = root
        .as_ref()
        .is_some_and(|r| !is_edge_error_status(r.status));
    let answered = |status: &Option<u16>| status.is_some_and(|s| !is_edge_error_status(Some(s)));
    let site_answered = root_from_target || documents.statuses().iter().any(answered);
    // The API catalog's anchors decide where the API rows evaluate. Its
    // off-origin declarations are followed only when an API row can apply
    // to the declared site type.
    let anchors = catalog_anchors(documents.document(API_CATALOG_DOCUMENT));
    let (discovery, declared) = {
        let settle = Settle {
            base: &base,
            enabled: input.follow_declarations,
            site_answered,
            api_rows_apply: matches!(input.site_type, None | Some(DeclaredSiteType::Api)),
            discovery: &MCP_DISCOVERY,
            fetch: &input.fetch,
            target_locality,
            timeout: per_check_timeout,
            deadline,
        };
        settle_endpoint_of_record(documents, &anchors, &settle)
    };
    // A handle without the token cannot sign, so from here every row and
    // request reads this run as one that never had it.
    let not_sent = if input.fetch.credentialed() {
        token_not_sent(
            input.token_host.as_ref(),
            declared.endpoint.as_deref(),
            declared.followed,
        )
    } else {
        None
    };
    if not_sent.is_some() {
        input.fetch = input.fetch.without_credential();
    }
    if let Some(sink) = input.progress.as_deref_mut() {
        sink.discovery(declared.endpoint.as_deref());
    }

    // Nothing from the target itself answered: unreachable from this vantage
    // point. Any real response, even a 401 or 404, is auditable evidence. A
    // declared host's answer is not the site's, so only discovery's
    // evidence counts.
    let discovery_status = |item: &EvidenceItem| {
        item.get("status")
            .and_then(|s| s.as_u64())
            .map(|s| s as u16)
    };
    let any_target_response = discovery
        .evidence
        .iter()
        .any(|e| discovery_status(e).is_some_and(|s| !is_edge_error_status(Some(s))));
    if !root_from_target && discovery.endpoint.is_none() && !any_target_response {
        let only_edge_errors = root.is_some()
            || discovery
                .evidence
                .iter()
                .any(|e| discovery_status(e).is_some_and(|s| is_edge_error_status(Some(s))));
        let reason = if only_edge_errors {
            format!(
                "{base} did not answer any probe (every response was a Cloudflare edge error, \
                 which means the host did not resolve or never replied). \
                 The site may be down, its DNS may be misconfigured, or it may block requests from datacenter IP ranges \
                 such as the auditor’s."
            )
        } else {
            format!(
                "{base} did not answer any probe (no HTTP response from the root fetch or MCP discovery). \
                 The site may be down, or it may block requests from datacenter IP ranges such as the auditor’s."
            )
        };
        let sibling = site
            .sibling
            .as_deref()
            .and_then(|s| Url::parse(s).ok())
            .and_then(|u| {
                u.host_str().map(|h| match u.port() {
                    Some(port) => format!("{h}:{port}"),
                    None => h.to_string(),
                })
            });
        let reason = match &sibling {
            Some(host) => format!("{reason} {host} answered."),
            None => reason,
        };
        return RunOutcome::Unreachable {
            reason,
            discovery: discovery.evidence,
            root_error: root_resp.error,
            sibling,
        };
    }

    let api = api_targets(&base, &anchors, &declared.api, input.fetch.site_origins()).map(Arc::new);
    let host_probes = Arc::new(HostProbes::default());

    let mut incomplete = false;
    let mut unported: Vec<Unported> = Vec::new();
    let retained_documents = Arc::new(discovery.documents.clone());
    let handler_ctx = |scoped_dirs: Arc<Vec<String>>,
                       retained: Arc<HashMap<String, String>>,
                       descriptions: Arc<HashMap<String, String>>,
                       session: Option<String>,
                       lanes: McpLaneEvidence| HandlerContext {
        base: base.clone(),
        host: host.clone(),
        mcp_endpoint: declared.endpoint.clone(),
        mcp_endpoint_followed: declared.followed,
        protocol_version: MCP_DISCOVERY.protocol_version,
        default_timeout: per_check_timeout.min(
            deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        ),
        root: root.clone(),
        scoped_dirs,
        retained_bodies: retained,
        retained_documents: Arc::clone(&retained_documents),
        api_targets: api.clone(),
        api_description_bodies: descriptions,
        api_host_probes: Arc::clone(&host_probes),
        fetch: input.fetch.clone(),
        mcp_session_id: session,
        mcp_lanes: lanes,
        mcp_auth: None,
        mcp_sign_in: None,
        deadline,
        target_locality,
    };

    // Wave 1: probe the antecedent-source checks unconditionally.
    let wave1: Vec<&'static WebCheck> = CHECKS
        .iter()
        .filter(|c| antecedents::is_wave1(c.id))
        .collect();
    let wave2: Vec<&'static WebCheck> = CHECKS
        .iter()
        .filter(|c| !antecedents::is_wave1(c.id))
        .collect();
    let ctx1 = handler_ctx(
        Arc::new(Vec::new()),
        Arc::new(HashMap::new()),
        Arc::new(HashMap::new()),
        None,
        McpLaneEvidence::default(),
    );
    let mut sources: HashMap<String, ProbeOutcome> = HashMap::new();
    let mut wave1_results: HashMap<&'static str, (EngineResult, Option<&'static str>)> =
        HashMap::new();
    for probed in run_wave(
        wave1.clone(),
        &ctx1,
        &input.handlers,
        input.concurrency,
        deadline,
        doh_withheld,
    ) {
        incomplete |= probed.incomplete;
        if let Some(outcome) = probed.outcome {
            sources.insert(probed.check.id.to_string(), outcome);
        }
        wave1_results.insert(probed.check.id, (probed.result, probed.unported));
    }

    // Whether the endpoint requires sign-in is settled once wave 1's wire
    // probes have answered, from their 401 or, when they drew none and were
    // served nothing, from the 401 that found the endpoint; their own rows
    // are then read again the way every later MCP row is. When that settles
    // nothing, a later row's 401 is read against the same metadata.
    let resolver = Arc::new(SignInResolver::new(
        declared.endpoint.clone(),
        declared.metadata.clone(),
        DirectSource {
            fetch: input.fetch.clone(),
            timeout: per_check_timeout,
            deadline_at: deadline,
        },
    ));
    let token_less = if input.fetch.credentialed() {
        let ctx = HandlerContext {
            fetch: ctx1.fetch.without_credential(),
            ..ctx1.clone()
        };
        let asked = ask_without_token(&wave1, &ctx, &input, deadline, doh_withheld);
        incomplete |= asked.1;
        Some(asked.0)
    } else {
        None
    };
    let mcp_auth = settle_mcp_auth(
        declared.challenge.as_ref(),
        token_less.as_ref().unwrap_or(&sources),
        &resolver,
    );
    for check in wave1
        .iter()
        .filter(|c| mcp_auth.is_some() && c.handler == HandlerBinding::Mcp)
    {
        if let Some(reread) = sources.get(check.id).and_then(sign_in_required_outcome) {
            wave1_results.insert(check.id, (to_result(check, reread.clone()), None));
            sources.insert(check.id.to_string(), reread);
        }
    }
    let mcp_sign_in = mcp_auth.is_none().then_some(resolver);

    let retained_body = |id: &str| -> String {
        sources
            .get(id)
            .and_then(|o| {
                o.evidence
                    .iter()
                    .find_map(|item| item.get("body").and_then(|b| b.as_str()))
            })
            .unwrap_or("")
            .to_string()
    };
    let llms_txt_body = retained_body("llms-txt");
    let sitemap_body = retained_body("sitemap");
    let openapi_body = retained_body("openapi");
    let scoped_dirs = Arc::new(enumerate_scoped_dirs(
        &llms_txt_body,
        &sitemap_body,
        &base,
        input.fetch.site_origins(),
    ));
    let mut retained: HashMap<String, String> = HashMap::new();
    if !llms_txt_body.is_empty() {
        retained.insert("llms-txt".to_string(), llms_txt_body);
    }
    if !openapi_body.is_empty() {
        retained.insert("openapi".to_string(), openapi_body);
    }
    let descriptions = Arc::new(api_description_bodies(
        sources
            .get("openapi")
            .map_or(&[][..], |o| o.evidence.as_slice()),
    ));
    let session = session_id_from(sources.get("mcp-initialize"));
    let lanes = McpLaneEvidence {
        modern: modern_lane_from(sources.get("mcp-server-discover")),
        legacy_advertised: advertised_capabilities(
            sources
                .get("mcp-initialize")
                .map_or(&[][..], |o| o.evidence.as_slice()),
        ),
        modern_advertised: advertised_capabilities(
            sources
                .get("mcp-server-discover")
                .map_or(&[][..], |o| o.evidence.as_slice()),
        ),
    };
    if let (Some(session_id), Some(endpoint)) = (&session, &declared.endpoint) {
        let timeout = per_check_timeout.min(
            deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        );
        notify_mcp_initialized(
            &input.fetch,
            endpoint,
            session_id,
            timeout,
            declared.followed,
        );
        if Instant::now() >= deadline {
            incomplete = true;
        }
    }

    let actx = AntecedentContext {
        site_type: input.site_type,
        mcp_endpoint: declared.endpoint.as_deref(),
        discovery_evidence: &discovery.evidence,
        follow_unmet: declared.unmet.as_ref(),
        root: root.as_deref(),
        sources: &sources,
        token_less: token_less.as_ref().unwrap_or(&sources),
        api_anchors: anchors.iter().any(|a| a.is_api()),
        mcp_auth: mcp_auth.as_deref(),
        mcp_lane: None,
    };
    // Gate: declared-type filter first, then the antecedent token.
    let gate = |check: &'static WebCheck| -> Option<EngineResult> {
        if !antecedents::site_type_applies(check.site_types, &actx) {
            return Some(na_result(
                check,
                NaReason::AntecedentUnmet,
                "not applicable to the declared site type",
            ));
        }
        let row_ctx = AntecedentContext {
            mcp_lane: McpOp::request_era(check),
            ..actx
        };
        match antecedents::resolve(check.antecedent, &row_ctx) {
            Resolution::NotApplicable => Some(na_result(
                check,
                NaReason::AntecedentUnmet,
                antecedents::unmet_evidence(check.antecedent),
            )),
            Resolution::NotApplicableBecause(evidence) => {
                Some(na_result(check, NaReason::AntecedentUnmet, evidence))
            }
            Resolution::DeclaredHost(unmet) => Some(na_at_host(
                na_result(check, unmet.reason, &unmet.url),
                Some(unmet.host),
            )),
            Resolution::AuthRequired(endpoint) => Some(na_at_host(
                na_result(check, NaReason::AuthRequired, &endpoint),
                host_of(&endpoint),
            )),
            Resolution::Error => Some(error_result(
                check,
                "antecedent unresolvable: root fetch failed",
            )),
            Resolution::Apply => None,
        }
    };

    let mut finalized: HashMap<&'static str, EngineResult> = HashMap::new();
    for check in &wave1 {
        // A wave-1 row its gate rejects keeps the gate's verdict, so an
        // unported handler only counts where its skip is the row.
        let result = match gate(check) {
            Some(gated) => gated,
            None => match wave1_results.remove(check.id) {
                Some((result, unported_kind)) => {
                    if let Some(kind) = unported_kind {
                        unported.push(Unported {
                            check_id: check.id,
                            kind,
                        });
                    }
                    result
                }
                None => error_result(check, "missing wave-1 result"),
            },
        };
        let result = finalize_optional(check, result);
        if let Some(sink) = input.progress.as_deref_mut() {
            sink.result(&result);
        }
        finalized.insert(check.id, result);
    }

    // Wave 2: gated checks resolve immediately; applicable ones probe with
    // the root fetch and wave-1 signals reused.
    let mut applicable: Vec<&'static WebCheck> = Vec::new();
    for check in &wave2 {
        match gate(check) {
            Some(gated) => {
                let result = finalize_optional(check, gated);
                if let Some(sink) = input.progress.as_deref_mut() {
                    sink.result(&result);
                }
                finalized.insert(check.id, result);
            }
            None => applicable.push(check),
        }
    }
    let mut ctx2 = handler_ctx(
        scoped_dirs,
        Arc::new(retained),
        descriptions,
        session,
        lanes,
    );
    ctx2.mcp_auth = mcp_auth.clone();
    ctx2.mcp_sign_in = mcp_sign_in;
    for probed in run_wave(
        applicable,
        &ctx2,
        &input.handlers,
        input.concurrency,
        deadline,
        doh_withheld,
    ) {
        incomplete |= probed.incomplete;
        if let Some(kind) = probed.unported {
            unported.push(Unported {
                check_id: probed.check.id,
                kind,
            });
        }
        let result = finalize_optional(probed.check, probed.result);
        if let Some(sink) = input.progress.as_deref_mut() {
            sink.result(&result);
        }
        finalized.insert(probed.check.id, result);
    }

    let results: Vec<EngineResult> = CHECKS
        .iter()
        .filter_map(|check| finalized.remove(check.id))
        .collect();
    let meta = ScorecardMeta {
        target_url: base.clone(),
        domain,
        site_hosts: site.site_hosts.map(Vec::from),
        mcp_endpoint: declared.endpoint.clone(),
        discovery_evidence: discovery.evidence.clone(),
        spec_version: input.spec_version.clone(),
        site_type: input.site_type,
        public_listing: false,
        follow_declarations: input.follow_declarations,
        declared_hosts: declared.trail.iter().map(|e| e.to_item()).collect(),
        declared_hosts_omitted: declared.omitted,
        vantage: WebVantage {
            network: if target_locality == Some(Locality::Local) {
                "local"
            } else {
                "public"
            }
            .to_string(),
            credentialed: input.fetch.presented(),
        },
    };
    let scorecard = build_web_scorecard(
        &results,
        &meta,
        (CHECKS, ALTERNATIVES),
        CATEGORY_ORDER,
        CATEGORIES,
        &ScoreConfig::default(),
    );
    RunOutcome::Complete(Box::new(RunReport {
        scorecard,
        results,
        complete: !incomplete,
        unported,
        target_locality,
        discovery,
        token_not_sent: not_sent,
    }))
}
