//! The audited site as a set of origins, the site's `site-origins.ts`. A
//! site is one origin, or the two origins of a `www.` and bare pair that
//! redirect to each other. Every question of the form "is this URL on the
//! audited site" goes through here, so the answer is the same at endpoint
//! resolution, the declared-hosts trail, the API anchors, the same-site
//! links, and the guard's redirect hops.

use url::Url;

/// Whether origins `a` and `b` are one origin, or both belong to the site's
/// origin set. Origins are serialized the WHATWG way: `https://host[:port]`.
pub fn same_site_origin(a: &str, b: &str, site_origins: &[String]) -> bool {
    a == b || (site_origins.iter().any(|o| o == a) && site_origins.iter().any(|o| o == b))
}

/// Whether `candidate` is on the same site as `base`; a URL that does not
/// parse is on no site.
pub fn on_site(candidate: &str, base: &str, site_origins: &[String]) -> bool {
    match (Url::parse(candidate), Url::parse(base)) {
        (Ok(c), Ok(b)) => same_site_origin(
            &c.origin().ascii_serialization(),
            &b.origin().ascii_serialization(),
            site_origins,
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> Vec<String> {
        vec![
            "https://example.com".to_string(),
            "https://www.example.com".to_string(),
        ]
    }

    #[test]
    fn the_two_hosts_of_a_folded_pair_are_one_site() {
        let base = "https://www.example.com/";
        assert!(on_site("https://example.com/mcp", base, &pair()));
        assert!(on_site("https://www.example.com:443/x", base, &pair()));
        assert!(!on_site("https://example.com/mcp", base, &[]));
        assert!(!on_site("https://cdn.example.com/x", base, &pair()));
        assert!(!on_site("http://example.com/", base, &pair()));
        assert!(!on_site("not a url", base, &pair()));
        assert!(same_site_origin(
            "https://other.test",
            "https://other.test",
            &pair()
        ));
    }
}
