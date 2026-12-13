//! The redirect chain: target validation, the hop loop, and its two refusal
//! exits.
//!
//! ```text
//! validate target ---- unparseable / non-http(s) / metadata / unclassifiable
//!       |                                   '--> blocked: ... (no request made)
//!       |-- not https (after the above) ---> not requested: not https
//!       v
//! hop 0 .. hop N   one request, through the audit's request memo when it has one
//!       |
//!       |-- not a redirect, or following is off --> return the response
//!       |
//!       '-- 3xx with Location
//!               |-- unparseable target --------------> blocked: unparseable redirect target
//!               |-- metadata host ------------------->  blocked: ... (redirect hop k)   [exit 1]
//!               |-- class differs from the target's ->  blocked: ... (redirect hop k)   [exit 2]
//!               |-- not https ----------------------> the 3xx itself, refused: not https
//!               |-- hop == N -----------------------> redirect limit exceeded (N hops)
//!               '-- otherwise ----------------------> next hop
//! ```
//!
//! Every hop is classified before it is contacted. A hop that lands in a
//! cloud-metadata range is refused outright, and a hop whose class differs
//! from the resolved target's class is refused too, so a run the user believes
//! is local never follows a redirect off the local network, and a public
//! target never steers the auditor into a private range. The memo answers a
//! hop before this check runs, so a redirect it holds is checked for every
//! caller that would follow it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use url::Url;

use super::CrossOriginRedirects;
use super::hop::{self, HopAnswer, HopContext, HopRecord};
use super::memo::RequestMemo;
use super::proxy;
use super::trust::TrustClass;
use crate::web_audit::credential::AUTHORIZATION;
use crate::web_audit::locality::{Locality, Resolver, classify_host};
use crate::web_audit::site_origins::same_site_origin;
use crate::web_audit::transport::{Request, Transport};

/// The shortest timeout a hop is sent with, however little budget is left.
const MIN_HOP_TIMEOUT: Duration = Duration::from_millis(1);

/// Hops followed before the chain is abandoned.
pub use crate::web_audit::registry::DEFAULT_MAX_REDIRECTS;

const REDIRECT_STATUSES: [u16; 5] = [301, 302, 303, 307, 308];

/// Whether a status is one the chain follows.
pub fn is_redirect(status: u16) -> bool {
    REDIRECT_STATUSES.contains(&status)
}

/// A URL the chain may contact, with the class it was contacted as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validated {
    /// The parsed URL.
    pub url: Url,
    /// Its locality class.
    pub class: Locality,
}

/// Validate the audit target before any request is made.
pub fn validate_target(raw: &str, resolver: &dyn Resolver) -> Result<Validated, String> {
    let url = Url::parse(raw).map_err(|_| format!("blocked: unparseable url: {raw}"))?;
    validate_url(url, None, resolver)
}

/// Validate a redirect destination against the target's class.
pub fn validate_hop(
    location: &str,
    current: &Url,
    target_class: Locality,
    hop: usize,
    resolver: &dyn Resolver,
) -> Result<Validated, String> {
    let next = current
        .join(location)
        .map_err(|_| format!("blocked: unparseable redirect target {location}"))?;
    validate_url(next, Some(target_class), resolver)
        .map_err(|reason| format!("{reason} (redirect hop {hop})"))
}

fn validate_url(
    url: Url,
    expected: Option<Locality>,
    resolver: &dyn Resolver,
) -> Result<Validated, String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("blocked: scheme {}: is not http(s)", url.scheme()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| "blocked: empty hostname".to_string())?;
    let class = classify_host(host, resolver).map_err(|e| format!("blocked: {e}"))?;
    if class == Locality::Metadata {
        let reason = crate::web_audit::locality::metadata_refusal(host);
        return Err(format!("blocked: {reason}"));
    }
    // A refusal the site would also make carries the site's wording, so
    // the evidence line matches anc.dev's for the same hop.
    if let Some(expected) = expected
        && class != expected
    {
        let reason = crate::web_audit::locality::site_block_reason(host).unwrap_or_else(|| {
            format!("redirect leaves the {expected} target for a {class} host {host}")
        });
        return Err(format!("blocked: {reason}"));
    }
    Ok(Validated { url, class })
}

/// Where a chain's hops go.
#[derive(Clone, Copy)]
pub enum HopSender<'a> {
    /// Straight to the transport, one request per hop.
    Direct(&'a dyn Transport),
    /// Through the audit's request memo, which answers an identical request
    /// from its record and sends the rest on their own threads.
    Memo(&'a RequestMemo, &'a Arc<dyn Transport + Send + Sync>),
}

impl std::fmt::Debug for HopSender<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HopSender::Direct(_) => f.write_str("Direct"),
            HopSender::Memo(memo, _) => f.debug_tuple("Memo").field(memo).finish(),
        }
    }
}

/// One request shape, re-sent at every hop of a chain.
pub struct ChainRequest<'a> {
    /// Where every hop goes.
    pub sender: HopSender<'a>,
    /// The resolver hop classification consults for names.
    pub resolver: &'a dyn Resolver,
    /// HTTP method.
    pub method: &'a str,
    /// Request headers, sent at every hop on the first hop's origin; a hop
    /// to another origin goes without a credential.
    pub headers: &'a [(String, String)],
    /// Request body, sent unchanged at every hop.
    pub body: Option<&'a [u8]>,
    /// When the fetch began; the first hop's budget runs from here.
    pub started: Instant,
    /// The deadline for the whole chain.
    pub deadline: Instant,
    /// The caller's cap for the body of the response it keeps.
    pub max_body_bytes: Option<usize>,
    /// Whether a 3xx is followed or returned as-is.
    pub follow_redirects: bool,
    /// Whether a 3xx is a failure naming its target.
    pub refuse_redirects: bool,
    /// What a hop off the site does, when hops are kept on the origin.
    pub cross_origin_redirects: Option<CrossOriginRedirects>,
    /// The origins that make up the audited site: a hop between two of them
    /// keeps the origin for `cross_origin_redirects`.
    pub site_origins: &'a [String],
    /// Hops followed before the chain is abandoned.
    pub max_redirects: usize,
}

impl std::fmt::Debug for ChainRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(n, _)| n.as_str()).collect();
        f.debug_struct("ChainRequest")
            .field("method", &self.method)
            .field("headers", &names)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("follow_redirects", &self.follow_redirects)
            .field("refuse_redirects", &self.refuse_redirects)
            .field("cross_origin_redirects", &self.cross_origin_redirects)
            .field("site_origins", &self.site_origins)
            .field("max_redirects", &self.max_redirects)
            .finish_non_exhaustive()
    }
}

/// How a chain that produced a response ended.
#[derive(Debug)]
pub enum ChainEnd {
    /// The answer the caller keeps, its body read as far as the caller's
    /// cap; a 3xx included when following is off.
    Answer(HopAnswer),
    /// A redirect to `http` the chain would otherwise follow: the redirect
    /// itself, never followed, and the refusal in the site's wording. The
    /// memo holds the redirect as the target sent it; the refusal is this
    /// caller's reading of it.
    InsecureRedirect {
        /// The 3xx that named the `http` location.
        answer: HopAnswer,
        /// `redirect refused: <status> to <location>: not https`.
        error: String,
    },
}

/// Run the chain from a validated target to the answer the caller keeps.
pub fn follow(chain: &ChainRequest<'_>, target: Validated) -> Result<ChainEnd, String> {
    let via_proxy = proxy::routes_via_proxy(target.class);
    let trust = TrustClass::for_locality(target.class);
    let origin = target.url.origin();
    let mut current = target.url;
    let keeps_redirect = !chain.follow_redirects
        || chain.cross_origin_redirects == Some(CrossOriginRedirects::Return);
    for hop in 0..=chain.max_redirects {
        // A first hop's budget runs from the same instant as the deadline,
        // so callers with the same timeout compare equal; a later hop gets
        // what is left of it.
        let started = if hop == 0 {
            chain.started
        } else {
            Instant::now()
        };
        let ctx = HopContext {
            started,
            deadline: chain.deadline,
            body_cap: chain.max_body_bytes,
            keeps_redirect,
        };
        let request = Request {
            method: chain.method.to_string(),
            url: current.to_string(),
            headers: hop_headers(chain.headers, current.origin() == origin),
            body: chain.body.map(<[u8]>::to_vec),
            timeout: chain
                .deadline
                .saturating_duration_since(started)
                .max(MIN_HOP_TIMEOUT),
            via_proxy,
            trust,
        };
        let record = match chain.sender {
            HopSender::Direct(transport) => hop::take(transport, &request, &ctx),
            HopSender::Memo(memo, transport) => memo.take(transport, request, ctx),
        };
        let answer = match record {
            HopRecord::Answer(answer) => answer,
            HopRecord::Failure(error) => return Err(error.message),
        };
        let location = is_redirect(answer.status)
            .then(|| answer.headers.get("location").map(str::to_string))
            .flatten();
        if let Some(location) = &location
            && chain.refuse_redirects
        {
            return Err(refused(answer.status, location));
        }
        if chain.follow_redirects
            && let Some(location) = location.as_deref()
        {
            let joined = current
                .join(location)
                .map_err(|_| format!("blocked: unparseable redirect target {location}"))?;
            if chain.cross_origin_redirects.is_some()
                && !same_site_origin(
                    &joined.origin().ascii_serialization(),
                    &origin.ascii_serialization(),
                    chain.site_origins,
                )
            {
                if chain.cross_origin_redirects == Some(CrossOriginRedirects::Refuse) {
                    return Err(refused(answer.status, location));
                }
                return Ok(ChainEnd::Answer(answer));
            }
            let next = validate_hop(location, &current, target.class, hop + 1, chain.resolver)?;
            if next.url.scheme() != "https" {
                let error = format!(
                    "redirect refused: {} to {location}: not https",
                    answer.status
                );
                return Ok(ChainEnd::InsecureRedirect { answer, error });
            }
            if hop == chain.max_redirects {
                return Err(limit_exceeded(chain.max_redirects));
            }
            current = next.url;
            continue;
        }
        return Ok(ChainEnd::Answer(answer));
    }
    Err(limit_exceeded(chain.max_redirects))
}

/// A hop's headers: a credential presented to the first hop's origin
/// never reaches another, whatever the call's redirect policy.
fn hop_headers(headers: &[(String, String)], same_origin: bool) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| same_origin || !name.eq_ignore_ascii_case(AUTHORIZATION))
        .cloned()
        .collect()
}

fn refused(status: u16, location: &str) -> String {
    format!("redirect refused: {status} to {location}")
}

fn limit_exceeded(max: usize) -> String {
    format!("redirect limit exceeded ({max} hops)")
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    struct PanicResolver;

    impl Resolver for PanicResolver {
        fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            panic!("{host} must classify without resolution")
        }
    }

    struct PublicResolver;

    impl Resolver for PublicResolver {
        fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, String> {
            Ok(vec!["93.184.216.34".parse().unwrap()])
        }
    }

    struct LocalResolver;

    impl Resolver for LocalResolver {
        fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, String> {
            Ok(vec!["10.0.0.5".parse().unwrap()])
        }
    }

    #[test]
    fn target_validation_names_each_refusal() {
        let err = validate_target("not a url", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: unparseable url: not a url");
        let err = validate_target("ftp://example.com/", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: scheme ftp: is not http(s)");
        let err = validate_target("http://169.254.169.254/", &PanicResolver).unwrap_err();
        assert_eq!(
            err,
            "blocked: ipv4 169.254.169.254 is in blocked range 169.254.0.0/16"
        );
        let err = validate_target("https://[fd20:ce::254]/", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: [fd20:ce::254] is a cloud metadata endpoint");
        let err = validate_target("https://100.100.100.200/", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: 100.100.100.200 is a cloud metadata endpoint");
        let err = validate_target("https://[fe80::a9fe:a9fe]/", &PanicResolver).unwrap_err();
        assert_eq!(
            err,
            "blocked: [fe80::a9fe:a9fe] is a cloud metadata endpoint"
        );
        let err = validate_target("https://168.63.129.16/", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: 168.63.129.16 is a cloud metadata endpoint");
        let err = validate_target("http://metadata.google.internal/", &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: cloud metadata hostnames are blocked");
        let ok = validate_target("http://localhost:8787/x", &PanicResolver).unwrap();
        assert_eq!(ok.class, Locality::Local);
        let ok = validate_target("https://example.com/", &PublicResolver).unwrap();
        assert_eq!(ok.class, Locality::Public);
    }

    #[test]
    fn hop_validation_refuses_metadata_and_class_crossings_with_the_hop_number() {
        let current = Url::parse("https://example.com/a").unwrap();
        let err = validate_hop(
            "http://[fd00:ec2::254]/",
            &current,
            Locality::Public,
            2,
            &PanicResolver,
        )
        .unwrap_err();
        assert!(err.starts_with("blocked: "), "{err}");
        assert!(err.ends_with("(redirect hop 2)"), "{err}");
        let err = validate_hop(
            "http://10.0.0.5/",
            &current,
            Locality::Public,
            1,
            &PanicResolver,
        )
        .unwrap_err();
        assert_eq!(
            err,
            "blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8 (redirect hop 1)"
        );
        let err = validate_hop(
            "http://intranet.corp/",
            &current,
            Locality::Public,
            1,
            &LocalResolver,
        )
        .unwrap_err();
        assert_eq!(
            err,
            "blocked: redirect leaves the public target for a local host intranet.corp (redirect hop 1)"
        );
        let err = validate_hop(
            "https://example.com/",
            &Url::parse("http://localhost:8787/a").unwrap(),
            Locality::Local,
            1,
            &PublicResolver,
        )
        .unwrap_err();
        assert_eq!(
            err,
            "blocked: redirect leaves the local target for a public host example.com (redirect hop 1)"
        );
        let err =
            validate_hop("http://[bad", &current, Locality::Public, 1, &PanicResolver).unwrap_err();
        assert_eq!(err, "blocked: unparseable redirect target http://[bad");
        let ok = validate_hop("/b", &current, Locality::Public, 1, &PublicResolver).unwrap();
        assert_eq!(ok.url.as_str(), "https://example.com/b");
    }

    #[test]
    fn a_public_target_never_follows_a_redirect_into_a_site_reserved_range() {
        let current = Url::parse("https://example.com/a").unwrap();
        let local = Url::parse("http://localhost:8787/a").unwrap();
        for (ip, range) in [
            ("192.0.0.8", "192.0.0.0/24"),
            ("192.0.2.1", "192.0.2.0/24"),
            ("192.88.99.1", "192.88.99.0/24"),
            ("198.19.255.255", "198.18.0.0/15"),
            ("198.51.100.7", "198.51.100.0/24"),
            ("203.0.113.9", "203.0.113.0/24"),
            ("239.255.255.250", "224.0.0.0/4"),
            ("255.255.255.255", "240.0.0.0/4"),
        ] {
            let hop = format!("http://{ip}/");
            let err =
                validate_hop(&hop, &current, Locality::Public, 1, &PanicResolver).unwrap_err();
            assert_eq!(
                err,
                format!("blocked: ipv4 {ip} is in blocked range {range} (redirect hop 1)")
            );
            let taken = validate_hop(&hop, &local, Locality::Local, 1, &PanicResolver).unwrap();
            assert_eq!(taken.class, Locality::Local, "{ip}");
        }
    }

    #[test]
    fn redirect_statuses_are_the_five_the_site_follows() {
        for status in [301, 302, 303, 307, 308] {
            assert!(is_redirect(status));
        }
        for status in [200, 300, 304, 404] {
            assert!(!is_redirect(status));
        }
    }
}
