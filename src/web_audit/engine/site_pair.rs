//! Pair resolution, the first step of every run: the site's `site-pair.ts`.
//! A host and its `www.` or bare sibling are one site when the root of
//! either answers its first request with a redirect to the other. The
//! audited host's root fetch doubles as the reachability probe, and the
//! first hop it takes is the observation; the sibling's root is requested
//! once, in parallel, status only, and never followed. A redirect to a
//! third host is not a fold, and neither is a sibling that gives no answer.

use std::sync::mpsc;
use std::time::Duration;

use url::Url;

use super::types::FetchHandle;
use crate::web_audit::fetch::body::STATUS_ONLY_BODY_BYTES;
use crate::web_audit::fetch::redirect::is_redirect;
use crate::web_audit::fetch::{FetchInit, FetchOptions, ProbeResponse, Refusal};
use crate::web_audit::locality::Locality;

const WWW_LABEL: &str = "www.";

/// The two hosts of one site name, each with the port the host carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SitePair {
    /// The bare host.
    pub apex: String,
    /// The bare host's `www.` sibling.
    pub www: String,
}

/// The `www.` and bare pair a website host belongs to, the site's
/// `sitePairOf` (`src/shared/audit-routes.ts`), or `None` for a host with
/// none: an IP literal, or anything that is not a dotted domain name.
/// `www.<a>` pairs as (`<a>`, `www.<a>`) when `<a>` is itself a dotted
/// domain; any other host pairs as (host, `www.` + host).
pub fn site_pair_of(host: &str) -> Option<SitePair> {
    let lowered = host.to_ascii_lowercase();
    if lowered.starts_with('[') {
        return None;
    }
    let (name, port) = match lowered.rfind(':') {
        Some(at) => lowered.split_at(at),
        None => (lowered.as_str(), ""),
    };
    if !is_dotted_domain(name) {
        return None;
    }
    let bare = match name.strip_prefix(WWW_LABEL) {
        Some(rest) if is_dotted_domain(rest) => rest,
        _ => name,
    };
    Some(SitePair {
        apex: format!("{bare}{port}"),
        www: format!("{WWW_LABEL}{bare}{port}"),
    })
}

/// The site's `isDottedDomain`: a dotted name that `DOMAIN_RE` accepts and
/// `IPV4_RE` does not.
fn is_dotted_domain(name: &str) -> bool {
    name.contains('.') && is_domain(name) && !is_ipv4_shaped(name)
}

/// `DOMAIN_RE`: 1 to 253 characters of labels, each a lowercase letter or
/// digit followed by up to 62 lowercase letters, digits or hyphens.
fn is_domain(name: &str) -> bool {
    (1..=253).contains(&name.len())
        && name.split('.').all(|label| {
            let bytes = label.as_bytes();
            bytes
                .first()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                && bytes.len() <= 63
                && bytes[1..]
                    .iter()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        })
}

/// `IPV4_RE`: four dot-separated runs of one to three digits.
fn is_ipv4_shaped(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Where the run's checks go and what the site is called.
#[derive(Clone, Debug)]
pub struct SiteResolution {
    /// The audited host's root, redirects followed.
    pub root: ProbeResponse,
    /// The origin the checks probe, with a trailing slash.
    pub base: String,
    /// The site's name: the audited host, or the bare host of a folded pair.
    pub name: String,
    /// Both hosts of a folded pair, bare first; `None` when the audit covers
    /// one host.
    pub site_hosts: Option<[String; 2]>,
    /// The sibling's origin, with a trailing slash, when it answered without
    /// redirecting to the audited host.
    pub sibling: Option<String>,
    /// The audited host's own origin, with a trailing slash.
    pub requested_base: String,
}

/// What [`resolve_site`] needs.
#[derive(Debug)]
pub struct ResolveSite<'a> {
    /// The run's fetch, its memo included.
    pub fetch: &'a FetchHandle,
    /// The audited origin's scheme.
    pub scheme: &'a str,
    /// The audited host, with a non-default port.
    pub domain: &'a str,
    /// Each root request's deadline.
    pub timeout: Duration,
    /// How long the sibling's root is awaited once the audited root's fetch
    /// has completed.
    pub sibling_wait: Duration,
    /// The audited host's class; a sibling of another class is not requested.
    pub target_locality: Option<Locality>,
}

/// Whether a root answered at all: a status that is not a throttle or a
/// server error.
fn answered(status: Option<u16>) -> bool {
    status.is_some_and(|s| s != 429 && s < 500)
}

/// The host a first-hop redirect lands on, when it lands on an `https` URL.
fn redirect_target(response: &ProbeResponse, request_url: &str) -> Option<String> {
    if !response.status.is_some_and(is_redirect) {
        return None;
    }
    let location = response.headers.get("location")?;
    let next = Url::parse(request_url).ok()?.join(location).ok()?;
    if next.scheme() != "https" {
        return None;
    }
    let host = next.host_str()?;
    Some(match next.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// Whether the sibling may be contacted: it is a host the operator did not
/// name, so it must be of the audited host's class, or public when that
/// host has none. A public target's sibling that resolves to a local
/// address is never reached, and neither is a local target's public one.
fn in_class(fetch: &FetchHandle, sibling_name: &str, target: Option<Locality>) -> bool {
    fetch.classify(sibling_name).ok() == Some(target.unwrap_or(Locality::Public))
}

/// The sibling's root, requested on its own thread so a stalled sibling
/// holds the run no longer than the wait, and only when [`in_class`].
fn request_sibling(
    input: &ResolveSite<'_>,
    sibling_name: &str,
    sibling_base: &str,
) -> mpsc::Receiver<ProbeResponse> {
    let (send, receive) = mpsc::channel();
    let target = input.target_locality;
    let fetch = input.fetch.clone();
    let name = sibling_name.to_string();
    let url = sibling_base.to_string();
    let opts = FetchOptions {
        timeout: input.timeout,
        max_body_bytes: Some(STATUS_ONLY_BODY_BYTES),
        follow_redirects: false,
        ..FetchOptions::default()
    };
    std::thread::spawn(move || {
        if in_class(&fetch, &name, target) {
            let _ = send.send(fetch.fetch(&url, &FetchInit::default(), &opts));
        }
    });
    receive
}

/// Resolve the site an audit of `input.domain` covers, the site's
/// `resolveSite`.
pub fn resolve_site(input: &ResolveSite<'_>) -> SiteResolution {
    let requested_base = format!("{}://{}/", input.scheme, input.domain);
    let opts = FetchOptions {
        timeout: input.timeout,
        ..FetchOptions::default()
    };
    let single = |root: ProbeResponse| SiteResolution {
        root,
        base: requested_base.clone(),
        name: input.domain.to_string(),
        site_hosts: None,
        sibling: None,
        requested_base: requested_base.clone(),
    };
    let pair = (input.scheme == "https")
        .then(|| site_pair_of(input.domain))
        .flatten();
    let Some(pair) = pair else {
        return single(
            input
                .fetch
                .fetch(&requested_base, &FetchInit::default(), &opts),
        );
    };

    let sibling_host = if input.domain == pair.www {
        &pair.apex
    } else {
        &pair.www
    };
    let sibling_base = format!("https://{sibling_host}/");
    let Some(sibling_name) = Url::parse(&sibling_base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
    else {
        return single(
            input
                .fetch
                .fetch(&requested_base, &FetchInit::default(), &opts),
        );
    };
    let sibling_root = request_sibling(input, &sibling_name, &sibling_base);
    // The first hop goes first, so the followed fetch reads that hop from
    // the run's memo and the wire carries one request for the root.
    let first = input.fetch.fetch(
        &requested_base,
        &FetchInit::default(),
        &FetchOptions {
            follow_redirects: false,
            ..opts.clone()
        },
    );
    let root = input
        .fetch
        .fetch(&requested_base, &FetchInit::default(), &opts);
    if root.refused == Some(Refusal::InsecureScheme) {
        return single(root);
    }

    let requested_lands_on_sibling = redirect_target(&first, &requested_base).as_deref()
        == Some(sibling_host.as_str())
        && in_class(input.fetch, &sibling_name, input.target_locality);
    let sibling = if requested_lands_on_sibling {
        sibling_root.try_recv().ok()
    } else {
        sibling_root.recv_timeout(input.sibling_wait).ok()
    };
    let sibling_lands_on_requested = sibling
        .as_ref()
        .and_then(|s| redirect_target(s, &sibling_base))
        .as_deref()
        == Some(input.domain);

    if requested_lands_on_sibling || sibling_lands_on_requested {
        return SiteResolution {
            root,
            base: if requested_lands_on_sibling {
                sibling_base
            } else {
                requested_base.clone()
            },
            name: pair.apex.clone(),
            site_hosts: Some([pair.apex, pair.www]),
            sibling: None,
            requested_base,
        };
    }
    SiteResolution {
        sibling: answered(sibling.and_then(|s| s.status)).then_some(sibling_base),
        ..single(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(apex: &str, www: &str) -> Option<SitePair> {
        Some(SitePair {
            apex: apex.to_string(),
            www: www.to_string(),
        })
    }

    #[test]
    fn a_dotted_domain_pairs_with_its_www_or_bare_sibling() {
        assert_eq!(
            site_pair_of("example.com"),
            pair("example.com", "www.example.com")
        );
        assert_eq!(
            site_pair_of("WWW.Example.com"),
            pair("example.com", "www.example.com")
        );
        assert_eq!(
            site_pair_of("docs.stripe.com:8443"),
            pair("docs.stripe.com:8443", "www.docs.stripe.com:8443")
        );
        assert_eq!(site_pair_of("www.com"), pair("www.com", "www.www.com"));
        for none in [
            "localhost",
            "intranet",
            "192.168.1.10",
            "[::1]:8443",
            "-bad.example",
            "under_score.example",
        ] {
            assert_eq!(site_pair_of(none), None, "{none}");
        }
        let long = format!("{}.com", "a".repeat(250));
        assert_eq!(site_pair_of(&long), None);
        let label = format!("{}.com", "a".repeat(64));
        assert_eq!(site_pair_of(&label), None);
    }

    /// The vendored functions this module mirrors, as the site wrote them:
    /// a re-pin that changes one fails here until the port follows it.
    #[test]
    fn the_ported_functions_match_the_vendored_site_source() {
        let source = include_str!("../vendored/audit-routes.ts");
        for line in [
            r"const DOMAIN_RE = /^(?=.{1,253}$)[a-z0-9](?:[a-z0-9-]{0,62})(?:\.[a-z0-9](?:[a-z0-9-]{0,62}))*$/;",
            r"const IPV4_RE = /^\d{1,3}(?:\.\d{1,3}){3}$/;",
            "const WWW_LABEL = 'www.';",
            "  return name.includes('.') && DOMAIN_RE.test(name) && !IPV4_RE.test(name);",
            "  if (lowered.startsWith('[')) return null;",
            "  const portAt = lowered.lastIndexOf(':');",
            "    name.startsWith(WWW_LABEL) && isDottedDomain(name.slice(WWW_LABEL.length)) ? name.slice(WWW_LABEL.length) : name;",
            "  return { apex: `${bare}${port}`, www: `${WWW_LABEL}${bare}${port}` };",
        ] {
            assert!(
                source.contains(line),
                "audit-routes.ts no longer reads: {line}"
            );
        }
    }
}
