//! The package record `anc skill install|update` reads: where it lives, and
//! which of its fields the install trusts.
//!
//! The record names the archive to download. The install reads only
//! `name`, `version`, and `source.{type,url,digest,size}`, and accepts the
//! record only when every one of them holds the shape below.

use serde_json::Value;

use super::SKILL_NAME;
use super::archive::MAX_UNPACKED_BYTES;

/// Where the package record is published.
pub const RECORD_URL: &str = "https://anc.dev/skill.json";

/// The largest record the install reads.
pub const MAX_RECORD_BYTES: usize = 1024 * 1024;

/// The fields of the record the install acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub version: String,
    pub url: String,
    pub digest: String,
    pub size: u64,
}

/// The URL the record is read from: [`RECORD_URL`], or in a debug build the
/// value of `ANC_SKILL_RECORD_URL` when it is set. A release build never
/// reads the variable.
pub fn record_url() -> Result<String, String> {
    #[cfg(debug_assertions)]
    if let Some(value) = std::env::var_os("ANC_SKILL_RECORD_URL") {
        let value = value
            .into_string()
            .map_err(|_| "ANC_SKILL_RECORD_URL is not UTF-8".to_string())?;
        check_url(&value).map_err(|e| format!("ANC_SKILL_RECORD_URL: {e}"))?;
        return Ok(value);
    }
    Ok(RECORD_URL.to_string())
}

/// Parses `body` as the record read from `record_url`. The archive URL must
/// be on the record's origin, so one origin stays the only root of trust.
pub fn parse_record(body: &[u8], record_url: &str) -> Result<Record, String> {
    let json: Value = serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?;
    let text = |value: Option<&Value>, key: &str| -> Result<String, String> {
        match value.and_then(Value::as_str) {
            Some(s) if !s.is_empty() => Ok(s.to_string()),
            _ => Err(format!("{key} is missing or not a string")),
        }
    };

    let name = text(json.get("name"), "name")?;
    if name != SKILL_NAME {
        return Err(format!("name is {name:?}, not {SKILL_NAME:?}"));
    }
    let version = text(json.get("version"), "version")?;
    if !version
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return Err(format!(
            "version {version:?} has characters outside [A-Za-z0-9.+-]"
        ));
    }

    let source = json.get("source");
    let source_type = text(source.and_then(|s| s.get("type")), "source.type")?;
    if source_type != "archive" {
        return Err(format!("source.type is {source_type:?}, not \"archive\""));
    }
    let url = text(source.and_then(|s| s.get("url")), "source.url")?;
    check_url(&url).map_err(|e| format!("source.url: {e}"))?;
    if origin(&url) != origin(record_url) {
        return Err("source.url is not on the record's origin".into());
    }
    let digest = text(source.and_then(|s| s.get("digest")), "source.digest")?;
    if !is_digest(&digest) {
        return Err(format!(
            "source.digest {digest:?} is not sha256:<64 lowercase hex>"
        ));
    }
    let size = source
        .and_then(|s| s.get("size"))
        .and_then(Value::as_u64)
        .ok_or("source.size is missing or not a non-negative integer")?;
    if size == 0 || size > MAX_UNPACKED_BYTES {
        return Err(format!(
            "source.size {size} is outside 1 to {} bytes",
            MAX_UNPACKED_BYTES
        ));
    }
    Ok(Record {
        version,
        url,
        digest,
        size,
    })
}

fn is_digest(digest: &str) -> bool {
    digest.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Whether `url` may be fetched: `https://`, or `http://` to the loopback
/// names `127.0.0.1` and `localhost`, with no user info, whitespace, control
/// characters, backslashes, or the `[ ] { }` that `curl` reads as a request
/// range or set anywhere in it.
pub fn check_url(url: &str) -> Result<(), String> {
    let (scheme, authority) = split(url).ok_or("not an http(s) URL with a host")?;
    if authority.contains('@') {
        return Err("a URL with user info is refused".into());
    }
    match scheme {
        "https" => Ok(()),
        _ if is_loopback(authority) => Ok(()),
        _ => Err("plain http is allowed only to 127.0.0.1 and localhost".into()),
    }
}

/// The scheme and host, with port, of an accepted URL, lowercased.
fn origin(url: &str) -> Option<(String, String)> {
    let (scheme, authority) = split(url)?;
    Some((scheme.to_string(), authority.to_ascii_lowercase()))
}

fn split(url: &str) -> Option<(&str, &str)> {
    if url
        .bytes()
        .any(|b| !b.is_ascii_graphic() || matches!(b, b'\\' | b'[' | b']' | b'{' | b'}'))
    {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    (!authority.is_empty()).then_some((scheme, authority))
}

fn is_loopback(authority: &str) -> bool {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    let port_ok =
        port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    port_ok && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = "https://anc.dev/skill.json";
    const DIGEST: &str = "sha256:0c720b37e73d2f290113a4b5abe5bc4b04ed3ef9e161930af46236f19b76632f";

    fn record(edit: impl Fn(&mut Value)) -> Vec<u8> {
        let mut v = serde_json::json!({
            "name": "agent-native-cli",
            "version": "0.6.0",
            "source": {
                "type": "archive",
                "url": "https://anc.dev/.well-known/agent-skills/agent-native-cli/0.6.0.tar.gz",
                "digest": DIGEST,
                "size": 276011,
            },
        });
        edit(&mut v);
        v.to_string().into_bytes()
    }

    #[test]
    fn a_record_with_every_field_in_shape_parses() {
        let parsed = parse_record(&record(|_| {}), RECORD).expect("valid");
        assert_eq!(parsed.version, "0.6.0");
        assert_eq!(parsed.digest, DIGEST);
        assert_eq!(parsed.size, 276011);
    }

    #[test]
    fn each_field_out_of_shape_refuses_the_record() {
        type Edit = Box<dyn Fn(&mut Value)>;
        let cases: Vec<(&str, Edit)> = vec![
            ("name", Box::new(|v| v["name"] = "other".into())),
            ("version chars", Box::new(|v| v["version"] = "0.6 0".into())),
            ("type", Box::new(|v| v["source"]["type"] = "git".into())),
            (
                "digest case",
                Box::new(|v| {
                    v["source"]["digest"] = DIGEST.to_uppercase().replace("SHA256", "sha256").into()
                }),
            ),
            (
                "digest length",
                Box::new(|v| v["source"]["digest"] = "sha256:abc".into()),
            ),
            (
                "digest algorithm",
                Box::new(|v| v["source"]["digest"] = DIGEST.replace("sha256", "sha512").into()),
            ),
            ("size zero", Box::new(|v| v["source"]["size"] = 0.into())),
            (
                "size over limit",
                Box::new(|v| v["source"]["size"] = (MAX_UNPACKED_BYTES + 1).into()),
            ),
            (
                "size fraction",
                Box::new(|v| v["source"]["size"] = 1.5.into()),
            ),
            (
                "size string",
                Box::new(|v| v["source"]["size"] = "10".into()),
            ),
            (
                "origin host",
                Box::new(|v| v["source"]["url"] = "https://example.com/a.tar.gz".into()),
            ),
            (
                "origin scheme",
                Box::new(|v| v["source"]["url"] = "http://anc.dev/a.tar.gz".into()),
            ),
            (
                "origin port",
                Box::new(|v| v["source"]["url"] = "https://anc.dev:444/a.tar.gz".into()),
            ),
            (
                "user info",
                Box::new(|v| v["source"]["url"] = "https://anc.dev@example.com/a.tar.gz".into()),
            ),
        ];
        for (name, edit) in cases {
            assert!(
                parse_record(&record(&edit), RECORD).is_err(),
                "{name} was accepted"
            );
        }
        assert!(parse_record(b"[]", RECORD).is_err());
        assert!(parse_record(b"", RECORD).is_err());
    }

    #[test]
    fn the_archive_origin_compares_case_insensitively() {
        let body = record(|v| {
            v["source"]["url"] = "https://ANC.dev/x.tar.gz".into();
        });
        assert!(parse_record(&body, RECORD).is_ok());
    }

    #[test]
    fn a_url_is_allowed_only_as_https_or_loopback_http() {
        for url in [
            "https://anc.dev/skill.json",
            "https://anc.dev:8443/skill.json",
            "http://127.0.0.1/skill.json",
            "http://127.0.0.1:8787/skill.json",
            "http://localhost:8787/skill.json",
            "http://LOCALHOST/skill.json",
        ] {
            assert!(check_url(url).is_ok(), "{url} was refused");
        }
        for url in [
            "",
            "anc.dev/skill.json",
            "ftp://anc.dev/skill.json",
            "file:///etc/passwd",
            "http://anc.dev/skill.json",
            "http://127.0.0.1.example.com/skill.json",
            "http://localhost.example.com/skill.json",
            "http://localhost:/skill.json",
            "http://localhost:80a/skill.json",
            "http://[::1]/skill.json",
            "http://127.0.0.1@example.com/skill.json",
            "https://user@anc.dev/skill.json",
            "https:///skill.json",
            "https://anc.dev/a b",
            "https://anc.dev/a\tb",
            "https://anc.dev\\@example.com/",
            "https://anc.dev/{a,b}.tar.gz",
            "https://anc.dev/a[1-9].tar.gz",
            "https://anc.dev/a]b",
            "https://anc.dev/a}b",
            "http://127.0.0.1:8787/[0-9]",
            "https://anc.dev/?q={a}",
        ] {
            assert!(check_url(url).is_err(), "{url:?} was accepted");
        }
    }
}
