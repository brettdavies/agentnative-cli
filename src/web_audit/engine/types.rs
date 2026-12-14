//! The contracts between the engine and its probe handlers, a mirror of the
//! site's `handlers/types.ts`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::api_targets::ApiTargets;
use super::discovery_documents::RetainedDocuments;
pub use super::sign_in::{McpAuthRequired, SignInResolver};
use crate::web_audit::credential::Credential;
use crate::web_audit::fetch::memo::RequestMemo;
use crate::web_audit::fetch::{FetchInit, FetchOptions, Fetcher, ProbeResponse};
use crate::web_audit::handlers::api_hygiene::HostProbes;
use crate::web_audit::locality::{ClassifyError, Locality, Resolver, classify_host};
use crate::web_audit::scorecard::{EvidenceItem, NaReason, RowAdvisory, ScorecardStatus};
use crate::web_audit::transport::{Transport, UreqTransport};

/// A handler's verdict before the engine finalizes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeStatus {
    /// The surface is present and valid.
    Pass,
    /// The surface works while violating a spec detail.
    Noncompliant,
    /// The surface is present but invalid.
    Broken,
    /// The surface is not there.
    Absent,
    /// The handler had nothing to probe, or a posture rules the row out.
    Na,
    /// An operational failure: transport error or timeout.
    Error,
}

impl ProbeStatus {
    /// Every verdict, as the site lists its `ProbeStatus` values.
    pub const ALL: [ProbeStatus; 6] = [
        ProbeStatus::Pass,
        ProbeStatus::Noncompliant,
        ProbeStatus::Broken,
        ProbeStatus::Absent,
        ProbeStatus::Na,
        ProbeStatus::Error,
    ];

    /// The site's `ProbeStatus` spelling, which evidence items carry.
    pub fn as_str(self) -> &'static str {
        match self {
            ProbeStatus::Pass => "pass",
            ProbeStatus::Noncompliant => "noncompliant",
            ProbeStatus::Broken => "broken",
            ProbeStatus::Absent => "absent",
            ProbeStatus::Na => "na",
            ProbeStatus::Error => "error",
        }
    }

    /// The scorecard status this verdict becomes.
    pub fn to_scorecard(self) -> ScorecardStatus {
        match self {
            ProbeStatus::Pass => ScorecardStatus::Pass,
            ProbeStatus::Noncompliant => ScorecardStatus::Noncompliant,
            ProbeStatus::Broken => ScorecardStatus::Broken,
            ProbeStatus::Absent => ScorecardStatus::Absent,
            ProbeStatus::Na => ScorecardStatus::NA,
            ProbeStatus::Error => ScorecardStatus::Error,
        }
    }
}

/// What a handler returns for one check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeOutcome {
    /// The verdict.
    pub status: ProbeStatus,
    /// Structured evidence rows, first row leading.
    pub evidence: Vec<EvidenceItem>,
    /// A handler-stated reason for an `Na` verdict.
    pub na_reason: Option<NaReason>,
    /// The row settled without a request, from an antecedent the run observed.
    pub unprobed: bool,
    /// How a passing row passed, when that is worth a note.
    pub advisory: Option<RowAdvisory>,
    /// The handler exhausted the remaining budget mid-probe.
    pub incomplete: bool,
    /// The answer carried a JSON-RPC `result`, which is what shows a
    /// handshake served a request. Engine-internal: the row's evidence is
    /// what reaches the scorecard.
    pub json_rpc_result: bool,
}

impl ProbeOutcome {
    /// A verdict with its evidence and nothing else set.
    pub fn new(status: ProbeStatus, evidence: Vec<EvidenceItem>) -> Self {
        ProbeOutcome {
            status,
            evidence,
            na_reason: None,
            unprobed: false,
            advisory: None,
            incomplete: false,
            json_rpc_result: false,
        }
    }

    /// The `na` verdict with one `why` line and no reason.
    pub fn na(why: &str) -> Self {
        ProbeOutcome::new(ProbeStatus::Na, vec![why_item(why)])
    }

    /// The `error` verdict with one `why` line.
    pub fn error(why: &str) -> Self {
        ProbeOutcome::new(ProbeStatus::Error, vec![why_item(why)])
    }
}

/// An evidence row carrying only a `why` list.
pub fn why_item(why: &str) -> EvidenceItem {
    let mut item = EvidenceItem::new();
    item.insert(
        "why".to_string(),
        serde_json::Value::Array(vec![serde_json::Value::String(why.to_string())]),
    );
    item
}

/// Whether the target serves the modern MCP era, read from the wave-1
/// `server/discover` probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpModernLane {
    /// `server/discover` answered with a JSON-RPC result.
    Present,
    /// It answered some other way.
    Unevidenced,
    /// It never got an answer.
    Unknown,
}

/// Era-lane facts the wave-1 MCP probes establish for the wave-2 rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpLaneEvidence {
    /// The modern lane's presence.
    pub modern: McpModernLane,
    /// Capability groups the legacy `initialize` result advertised.
    pub legacy_advertised: Vec<String>,
    /// Capability groups the modern `server/discover` result advertised.
    pub modern_advertised: Vec<String>,
}

impl Default for McpLaneEvidence {
    fn default() -> Self {
        McpLaneEvidence {
            modern: McpModernLane::Unknown,
            legacy_advertised: Vec::new(),
            modern_advertised: Vec::new(),
        }
    }
}

/// The transport, resolver and identity every probe in a run shares, the
/// run's request memo once the run opens one, and the token it presents to
/// the MCP endpoint, when it has one.
#[derive(Clone)]
pub struct FetchHandle {
    transport: Arc<dyn Transport + Send + Sync>,
    resolver: Arc<dyn Resolver + Send + Sync>,
    user_agent: Arc<str>,
    memo: Option<RequestMemo>,
    credential: Option<Credential>,
    site_origins: Arc<[String]>,
    presented: Arc<AtomicBool>,
}

impl std::fmt::Debug for FetchHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchHandle")
            .field("user_agent", &self.user_agent)
            .field("memo", &self.memo)
            .field("credential", &self.credential)
            .field("site_origins", &self.site_origins)
            .finish_non_exhaustive()
    }
}

impl FetchHandle {
    /// Bind a run to its transport, resolver and User-Agent.
    pub fn new(
        transport: Arc<dyn Transport + Send + Sync>,
        resolver: Arc<dyn Resolver + Send + Sync>,
        user_agent: &str,
    ) -> Self {
        FetchHandle {
            transport,
            resolver,
            user_agent: Arc::from(user_agent),
            memo: None,
            credential: None,
            site_origins: Arc::from([]),
            presented: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Bind a run to the production transport, classifying through the resolver
    /// its connections use, so a connection goes to the addresses its hop was
    /// classified by.
    pub fn over_ureq(transport: UreqTransport, user_agent: &str) -> Self {
        let resolver = transport.resolver();
        Self::new(Arc::new(transport), resolver, user_agent)
    }

    /// This handle presenting `credential` to the MCP endpoint. Only
    /// [`crate::web_audit::engine::mcp_wire::post_as_client`] sends it;
    /// [`FetchHandle::fetch`] never does.
    pub fn with_credential(&self, credential: Credential) -> Self {
        FetchHandle {
            credential: Some(credential),
            ..self.clone()
        }
    }

    /// This handle with no token, for asking what a client without one sees.
    pub fn without_credential(&self) -> Self {
        FetchHandle {
            credential: None,
            ..self.clone()
        }
    }

    /// Whether this handle holds a token it can present.
    pub fn credentialed(&self) -> bool {
        self.credential.is_some()
    }

    /// Whether a request of this run carried the token. A request that drew
    /// no answer counts, since the header may have reached the server.
    pub fn presented(&self) -> bool {
        self.presented.load(Ordering::Relaxed)
    }

    /// The token's header for a request about to go out, which marks the
    /// token as presented.
    pub(crate) fn present_credential(&self) -> Option<(String, String)> {
        let credential = self.credential.as_ref()?;
        self.presented.store(true, Ordering::Relaxed);
        Some(credential.header())
    }

    /// This handle with every fetch going through `memo`.
    pub fn with_memo(&self, memo: RequestMemo) -> Self {
        FetchHandle {
            memo: Some(memo),
            ..self.clone()
        }
    }

    /// This handle with the origins of a folded site: both hosts of a `www.`
    /// and bare pair that redirect to each other.
    pub fn with_site_origins(&self, site_origins: Vec<String>) -> Self {
        FetchHandle {
            site_origins: Arc::from(site_origins),
            ..self.clone()
        }
    }

    /// The origins of a folded site, empty when the site is one origin.
    pub fn site_origins(&self) -> &[String] {
        &self.site_origins
    }

    /// Fetch through the guard. Never fails; failures come back as a
    /// response with `status: None`.
    pub fn fetch(&self, url: &str, init: &FetchInit, opts: &FetchOptions) -> ProbeResponse {
        let fetcher = match &self.memo {
            Some(memo) => {
                Fetcher::memoized(&self.transport, &*self.resolver, &self.user_agent, memo)
            }
            None => Fetcher::new(&*self.transport, &*self.resolver, &self.user_agent),
        };
        fetcher
            .with_site_origins(&self.site_origins)
            .fetch(url, init, opts)
    }

    /// Classify a host with the run's resolver.
    pub fn classify(&self, host: &str) -> Result<Locality, ClassifyError> {
        classify_host(host, &*self.resolver)
    }

    /// Validate a URL the way the guard validates a target, without
    /// fetching it: the class it would connect to, or the `blocked:` reason.
    pub fn validate(&self, url: &str) -> Result<Locality, String> {
        crate::web_audit::fetch::redirect::validate_target(url, &*self.resolver).map(|v| v.class)
    }
}

/// Everything a handler sees for one check.
#[derive(Clone, Debug)]
pub struct HandlerContext {
    /// Normalized base URL: scheme, host and a trailing slash.
    pub base: String,
    /// Target hostname, for `{host}` substitution.
    pub host: String,
    /// Discovered MCP endpoint, if any.
    pub mcp_endpoint: Option<String>,
    /// The endpoint is on a declared host, pinned by proof of control, so
    /// no probe of it or of a document on its origin takes a redirect.
    pub mcp_endpoint_followed: bool,
    /// The legacy protocol version the registry pins.
    pub protocol_version: &'static str,
    /// Per-request timeout when a check sets none, already bounded by the budget.
    pub default_timeout: Duration,
    /// The single canonical root fetch, shared by every root-reading check.
    pub root: Option<Arc<ProbeResponse>>,
    /// Section directories for the scoped llms.txt probes.
    pub scoped_dirs: Arc<Vec<String>>,
    /// Wave-1 bodies keyed by check id.
    pub retained_bodies: Arc<HashMap<String, String>>,
    /// The documents discovery kept, by retained-document key.
    pub retained_documents: Arc<RetainedDocuments>,
    /// Where the API rows evaluate; `None` when the API catalog lists no
    /// API anchor and they evaluate the audited origin.
    pub api_targets: Option<Arc<ApiTargets>>,
    /// The descriptions the OpenAPI row retained, by declared URL.
    pub api_description_bodies: Arc<HashMap<String, String>>,
    /// The anchor-host GETs both hygiene rows share.
    pub api_host_probes: Arc<HostProbes>,
    /// The run's transport, resolver and identity.
    pub fetch: FetchHandle,
    /// Session id from wave-1 `initialize`, when the server issued one.
    pub mcp_session_id: Option<String>,
    /// Era-lane evidence from the wave-1 MCP probes.
    pub mcp_lanes: McpLaneEvidence,
    /// Set once the endpoint is known to require sign-in, so a 401 from it
    /// reads as that rather than as a defect.
    pub mcp_auth: Option<Arc<McpAuthRequired>>,
    /// Set when wave 1 did not settle that the endpoint requires sign-in:
    /// reads a 401 a later row drew against the endpoint's RFC 9728
    /// metadata, which then reads as sign-in the same way.
    pub mcp_sign_in: Option<Arc<SignInResolver>>,
    /// The per-audit deadline.
    pub deadline: Instant,
    /// The target's locality class, when it could be classified; nested
    /// probes must stay within it.
    pub target_locality: Option<Locality>,
}

impl HandlerContext {
    /// Budget left before the per-audit deadline, never below one millisecond.
    pub fn remaining(&self) -> Duration {
        self.deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1))
    }

    /// A check's `with.timeout` (seconds) or the default, bounded by the budget.
    pub fn timeout_for(&self, check_timeout_seconds: Option<f64>) -> Duration {
        let wanted = match check_timeout_seconds {
            Some(secs) => Duration::from_millis((secs * 1000.0).round() as u64),
            None => self.default_timeout,
        };
        wanted.min(self.remaining())
    }

    /// The default fetch options for this check.
    pub fn fetch_options(&self, check_timeout_seconds: Option<f64>) -> FetchOptions {
        FetchOptions {
            timeout: self.timeout_for(check_timeout_seconds),
            ..FetchOptions::default()
        }
    }

    /// Validate a URL a handler found in the target's own documents. A
    /// class-crossing candidate is refused with a `blocked:` reason: a
    /// local run never egresses to a public host it was not pointed at,
    /// and a public run never probes the auditor's private network. While the
    /// target's class is unknown every candidate is refused, since neither can
    /// be ruled out.
    pub fn validate_nested(&self, url: &str) -> Result<(), String> {
        let class = self.fetch.validate(url)?;
        if self.target_locality == Some(class) {
            return Ok(());
        }
        let host = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let reason = crate::web_audit::locality::site_block_reason(&host).unwrap_or_else(|| {
            match self.target_locality {
                Some(target) => format!("{host} is a {class} host outside the {target} target"),
                None => format!("{host} is a {class} host, and the target's class is unknown"),
            }
        });
        Err(format!("blocked: {reason}"))
    }
}
