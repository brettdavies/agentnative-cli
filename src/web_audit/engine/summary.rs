//! The compact evidence line each result row carries, a mirror of the
//! site's `summarizeEvidence`. The strings are part of the byte-parity
//! contract, so every branch reproduces the site's formatting, including
//! how JavaScript prints a missing or null field inside a template.

use serde_json::Value;

use super::types::{ProbeOutcome, ProbeStatus};
use crate::web_audit::handlers::ard_manifest::ard_manifest_evidence;
use crate::web_audit::handlers::evidence_cap::{cut_value, first_few};
use crate::web_audit::handlers::mcp::ops::{Family, McpOp};
use crate::web_audit::handlers::server_card::server_card_evidence;
use crate::web_audit::registry::{EvalBinding, HandlerBinding, WebCheck};
use crate::web_audit::scorecard::EvidenceItem;

/// How a template literal prints a value: `undefined` for a missing key,
/// `null` for JSON null, the bare text for a string, JavaScript's number
/// form, `true`/`false`, elements joined by commas for an array, and
/// `[object Object]` for an object.
pub fn js_str(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::Null => String::new(),
                other => js_str(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// JavaScript truthiness for the `if (x)` checks the site makes.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// `a ?? b`: the value unless it is missing or null.
fn coalesce<'a>(value: Option<&'a Value>, fallback: &'a str) -> String {
    match value {
        None | Some(Value::Null) => fallback.to_string(),
        Some(v) => js_str(Some(v)),
    }
}

fn why_lines(item: &EvidenceItem) -> Option<Vec<String>> {
    item.get("why")?
        .as_array()
        .map(|items| items.iter().map(|v| js_str(Some(v))).collect())
}

fn joined_why(item: &EvidenceItem, separator: &str) -> Option<String> {
    why_lines(item).map(|lines| lines.join(separator))
}

/// The one-line evidence summary for a finalized outcome.
pub fn summarize_evidence(check: &WebCheck, outcome: &ProbeOutcome) -> String {
    let empty = EvidenceItem::new();
    let first = outcome.evidence.first().unwrap_or(&empty);
    if outcome.status == ProbeStatus::Na {
        return joined_why(first, "; ").unwrap_or_else(|| "not applicable".to_string());
    }

    if check.handler == HandlerBinding::ProtectedResource {
        return joined_why(first, "; ").unwrap_or_default();
    }

    if check.handler == HandlerBinding::ServerCard {
        return server_card_evidence(outcome);
    }

    if check.handler == HandlerBinding::ArdManifest {
        return ard_manifest_evidence(outcome);
    }

    if check.handler == HandlerBinding::Mcp {
        if truthy(first.get("error")) {
            return format!(
                "{}: {}",
                js_str(first.get("url")),
                js_str(first.get("error"))
            );
        }
        let op = with_op(check);
        // An enforcement row's reason is its whole finding, whatever its status.
        let enforcement = op
            .as_deref()
            .and_then(McpOp::parse)
            .is_some_and(|o| o.spec().family == Family::Enforcement);
        if (enforcement
            || matches!(
                outcome.status,
                ProbeStatus::Absent | ProbeStatus::Noncompliant
            ))
            && let Some(why) = joined_why(first, "; ")
        {
            return why;
        }
        // An errored handshake never answered, so it has no serverInfo to name.
        if op.as_deref() == Some("initialize") && outcome.status != ProbeStatus::Error {
            return match server_info_name(first) {
                Some(name) => format!(
                    "serverInfo {}, protocol {}",
                    cut_value(&name),
                    cut_value(&js_str(first.get("protocolVersion")))
                ),
                None => "no serverInfo in initialize result".to_string(),
            };
        }
        if op.as_deref() == Some("server-discover") && first.contains_key("supported_versions") {
            return match first.get("supported_versions").and_then(Value::as_array) {
                Some(versions) => {
                    let cut: Vec<String> = versions
                        .iter()
                        .map(|v| cut_value(&js_str(Some(v))))
                        .collect();
                    let name = first.get("serverInfo").and_then(|info| info.get("name"));
                    format!(
                        "supports {}, serverInfo {}",
                        first_few(&cut).join(", "),
                        cut_value(&coalesce(name, "missing"))
                    )
                }
                None => "no supportedVersions in the server/discover result".to_string(),
            };
        }
        if first.contains_key("tools") {
            return match first.get("tools").and_then(Value::as_array) {
                Some(tools) => format!(
                    "{} tools, {} with input schema",
                    tools.len(),
                    js_str(first.get("with_input_schema"))
                ),
                None => "no tools array".to_string(),
            };
        }
        if first.contains_key("error_code") {
            return format!("error code {}", js_str(first.get("error_code")));
        }
    }

    if check.handler == HandlerBinding::CorsPreflight {
        let side = |label: &str, row: Option<&EvidenceItem>| -> String {
            match row {
                Some(row) => {
                    let outcome = match row.get("error") {
                        Some(v) if !v.is_null() => js_str(Some(v)),
                        _ => coalesce(row.get("status"), "error"),
                    };
                    format!(
                        "{label} {outcome} allow-origin {}",
                        coalesce(row.get("allow_origin"), "absent")
                    )
                }
                None => label.to_string(),
            }
        };
        let probe = |name: &str| {
            outcome
                .evidence
                .iter()
                .find(|e| e.get("probe").and_then(Value::as_str) == Some(name))
        };
        return format!(
            "{}; {}",
            side("preflight", probe("preflight")),
            side("post", probe("post"))
        );
    }

    if check.handler == HandlerBinding::DnsDoh {
        let hit = outcome.evidence.iter().find(|e| {
            e.get("answers")
                .and_then(Value::as_f64)
                .is_some_and(|n| n > 0.0)
        });
        return match hit {
            Some(hit) => format!(
                "{}: {} record(s) via {}",
                js_str(hit.get("name")),
                js_str(hit.get("answers")),
                js_str(hit.get("resolver"))
            ),
            None => "no DNS-AID records".to_string(),
        };
    }

    if check.handler == HandlerBinding::Webmcp
        && let Some(hit) = outcome
            .evidence
            .iter()
            .find(|e| e.get("marker").is_some_and(Value::is_string))
    {
        return format!(
            "{} -> {} ({})",
            js_str(hit.get("url")),
            js_str(hit.get("status")),
            js_str(hit.get("marker"))
        );
    }

    if check.handler == HandlerBinding::LlmsTxtQuality {
        if let Some(line) = link_evidence(outcome) {
            return line;
        }
        // An item with no response status reports on the retained llms.txt body,
        // not on a fetch. Every reason prints: a format miss reports three
        // findings and the row turns on any of them.
        if outcome.status != ProbeStatus::Error
            && first.get("status").is_none()
            && let Some(why) = joined_why(first, "; ").filter(|why| !why.is_empty())
        {
            return match first.get("url") {
                None => why,
                url => format!("{}: {why}", js_str(url)),
            };
        }
    }

    if check.eval == Some(EvalBinding::LegacyAliasRedirects) {
        let wanted = if outcome.status == ProbeStatus::Pass {
            "pass"
        } else {
            "broken"
        };
        let decisive = outcome
            .evidence
            .iter()
            .find(|e| e.get("alias_verdict").and_then(Value::as_str) == Some(wanted))
            .unwrap_or(first);
        let note = why_lines(decisive).and_then(|lines| lines.into_iter().next());
        return format!(
            "{} -> {}{}",
            coalesce(decisive.get("url"), check.id),
            coalesce(decisive.get("status"), "error"),
            note.filter(|n| !n.is_empty())
                .map(|n| format!(" ({n})"))
                .unwrap_or_default()
        );
    }

    // A row over several targets names the target that decided it.
    let decisive = outcome
        .evidence
        .iter()
        .find(|e| e.get("target_status").and_then(Value::as_str) == Some(outcome.status.as_str()));
    let item = match decisive {
        Some(item) => item,
        None if outcome.status == ProbeStatus::Pass => outcome
            .evidence
            .iter()
            .find(|e| truthy(e.get("ok")))
            .unwrap_or(first),
        None => first,
    };
    if truthy(item.get("error")) {
        return format!("{}: {}", js_str(item.get("url")), js_str(item.get("error")));
    }
    let why = why_lines(item).and_then(|lines| lines.last().cloned());
    if let Some(blocked) = item.get("blocked").and_then(Value::as_str) {
        return format!(
            "{}: {}",
            coalesce(item.get("url"), check.id),
            why.unwrap_or_else(|| blocked.to_string())
        );
    }
    let is_miss = matches!(
        outcome.status,
        ProbeStatus::Broken | ProbeStatus::Absent | ProbeStatus::Error
    );
    format!(
        "{} -> {}{}",
        coalesce(item.get("url"), check.id),
        coalesce(item.get("status"), "error"),
        why.filter(|w| is_miss && !w.is_empty())
            .map(|w| format!(" ({w})"))
            .unwrap_or_default()
    )
}

/// The links row names the link whose own verdict decided it: the first
/// link probed may have resolved while a later one missed.
fn link_evidence(outcome: &ProbeOutcome) -> Option<String> {
    let link = outcome
        .evidence
        .iter()
        .find(|e| e.get("link_verdict").and_then(Value::as_str) == Some(outcome.status.as_str()))?;
    let url = js_str(link.get("url"));
    if truthy(link.get("error")) {
        return Some(format!("{url}: {}", js_str(link.get("error"))));
    }
    let why = joined_why(link, "; ");
    if !link.get("status").is_some_and(Value::is_number) {
        let reason = why.unwrap_or_else(|| js_str(link.get("blocked")));
        return Some(format!("{url}: {reason}"));
    }
    let status = js_str(link.get("status"));
    Some(match why {
        None => format!("{url} -> {status}"),
        Some(why) => format!("{url} -> {status} ({why})"),
    })
}

fn with_op(check: &WebCheck) -> Option<String> {
    serde_json::from_str::<Value>(check.with_json)
        .ok()?
        .get("op")?
        .as_str()
        .map(str::to_string)
}

fn server_info_name(item: &EvidenceItem) -> Option<String> {
    let name = item.get("serverInfo")?.get("name")?;
    truthy(Some(name)).then(|| js_str(Some(name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_audit::registry::check_by_id;
    use serde_json::json;

    fn outcome(status: ProbeStatus, items: Vec<Value>) -> ProbeOutcome {
        ProbeOutcome::new(
            status,
            items
                .into_iter()
                .map(|v| v.as_object().cloned().unwrap())
                .collect(),
        )
    }

    #[test]
    fn js_string_coercion_matches_a_template_literal() {
        assert_eq!(js_str(None), "undefined");
        assert_eq!(js_str(Some(&Value::Null)), "null");
        assert_eq!(js_str(Some(&json!(404))), "404");
        assert_eq!(js_str(Some(&json!(["a", null, 2]))), "a,,2");
        assert_eq!(js_str(Some(&json!({"k": 1}))), "[object Object]");
    }

    #[test]
    fn http_rows_summarize_the_decisive_item() {
        let check = check_by_id("llms-txt").unwrap();
        let pass = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/a", "status": 404, "ok": false, "why": ["status 404 not in [200]"]}),
                json!({"url": "https://x/llms.txt", "status": 200, "ok": true, "why": ["status 200 in [200]"]}),
            ],
        );
        assert_eq!(
            summarize_evidence(check, &pass),
            "https://x/llms.txt -> 200"
        );
        let absent = outcome(
            ProbeStatus::Absent,
            vec![
                json!({"url": "https://x/llms.txt", "status": 404, "ok": false, "why": ["status 404 not in [200]"]}),
            ],
        );
        assert_eq!(
            summarize_evidence(check, &absent),
            "https://x/llms.txt -> 404 (status 404 not in [200])"
        );
        let failed = outcome(
            ProbeStatus::Error,
            vec![
                json!({"url": "https://x/llms.txt", "status": null, "ok": false, "why": ["request failed: TimeoutError: deadline exceeded"], "error": "TimeoutError: deadline exceeded"}),
            ],
        );
        assert_eq!(
            summarize_evidence(check, &failed),
            "https://x/llms.txt: TimeoutError: deadline exceeded"
        );
        let na = outcome(
            ProbeStatus::Na,
            vec![json!({"why": ["no resolvable probe URL"]})],
        );
        assert_eq!(summarize_evidence(check, &na), "no resolvable probe URL");
        let bare_na = outcome(ProbeStatus::Na, vec![]);
        assert_eq!(summarize_evidence(check, &bare_na), "not applicable");
    }

    #[test]
    fn mcp_rows_summarize_by_op_and_shape() {
        let init = check_by_id("mcp-initialize").unwrap();
        let good = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "serverInfo": {"name": "demo"}, "protocolVersion": "2025-06-18"}),
            ],
        );
        assert_eq!(
            summarize_evidence(init, &good),
            "serverInfo demo, protocol 2025-06-18"
        );
        let no_info = outcome(
            ProbeStatus::Broken,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "serverInfo": null, "protocolVersion": null}),
            ],
        );
        assert_eq!(
            summarize_evidence(init, &no_info),
            "no serverInfo in initialize result"
        );
        let busy = outcome(
            ProbeStatus::Error,
            vec![
                json!({"url": "https://x/mcp", "status": 408, "error": null, "why": ["the target answered HTTP 408 Request Timeout; not scored"]}),
            ],
        );
        assert_eq!(
            summarize_evidence(init, &busy),
            "https://x/mcp -> 408 (the target answered HTTP 408 Request Timeout; not scored)"
        );
        let refused = outcome(
            ProbeStatus::Absent,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "error_code": -32601, "why": ["no modern lane: server/discover refused with code -32601"]}),
            ],
        );
        let discover = check_by_id("mcp-server-discover").unwrap();
        assert_eq!(
            summarize_evidence(discover, &refused),
            "no modern lane: server/discover refused with code -32601"
        );
        let tools = check_by_id("mcp-tools-list").unwrap();
        let listed = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "tools": ["a", "b"], "with_input_schema": 1}),
            ],
        );
        assert_eq!(
            summarize_evidence(tools, &listed),
            "2 tools, 1 with input schema"
        );
        let unknown = check_by_id("mcp-unknown-method").unwrap();
        let coded = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "error_code": -32601}),
            ],
        );
        assert_eq!(summarize_evidence(unknown, &coded), "error code -32601");
    }

    fn initialized(name: &str, protocol: Value) -> String {
        let init = check_by_id("mcp-initialize").unwrap();
        let answered = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "serverInfo": {"name": name}, "protocolVersion": protocol}),
            ],
        );
        summarize_evidence(init, &answered)
    }

    fn discovered(versions: Value, server_info: Value) -> String {
        let discover = check_by_id("mcp-server-discover").unwrap();
        let answered = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/mcp", "status": 200, "error": null, "supported_versions": versions, "serverInfo": server_info}),
            ],
        );
        summarize_evidence(discover, &answered)
    }

    #[test]
    fn the_initialize_row_cuts_the_server_name_and_protocol_at_200_units() {
        assert_eq!(
            initialized(&"n".repeat(250), json!("p".repeat(201))),
            format!(
                "serverInfo {}..., protocol {}...",
                "n".repeat(200),
                "p".repeat(200)
            )
        );
    }

    #[test]
    fn a_cut_never_splits_a_character_pair() {
        let straddling = format!("{}\u{1D538}{}", "a".repeat(199), "b".repeat(10));
        assert_eq!(
            initialized(&straddling, json!("2025-06-18")),
            format!("serverInfo {}..., protocol 2025-06-18", "a".repeat(199))
        );
        let fits = format!("{}\u{1D538}{}", "a".repeat(198), "b".repeat(10));
        assert_eq!(
            initialized(&fits, json!("2025-06-18")),
            format!(
                "serverInfo {}\u{1D538}..., protocol 2025-06-18",
                "a".repeat(198)
            )
        );
    }

    #[test]
    fn the_discover_row_names_five_versions_and_cuts_each_value() {
        assert_eq!(
            discovered(
                json!(["v1", "v".repeat(205), "v3", null, 5, "v6", "v7"]),
                json!({"name": "s".repeat(201)})
            ),
            format!(
                "supports v1, {}..., v3, null, 5, and 2 more, serverInfo {}...",
                "v".repeat(200),
                "s".repeat(200)
            )
        );
    }

    #[test]
    fn the_discover_row_falls_back_only_when_the_name_is_missing_or_null() {
        assert_eq!(
            discovered(json!(["v1"]), json!({"name": ""})),
            "supports v1, serverInfo "
        );
        assert_eq!(
            discovered(json!(["v1"]), json!({"name": null})),
            "supports v1, serverInfo missing"
        );
    }

    #[test]
    fn cors_dns_webmcp_and_alias_rows_have_their_own_lines() {
        let cors = check_by_id("mcp-cors-preflight").unwrap();
        let pair = outcome(
            ProbeStatus::Na,
            vec![
                json!({"probe": "preflight", "url": "u", "status": 204, "allow_origin": null, "error": null, "why": ["no Allow-Origin on the preflight or the POST: consistent no-CORS posture"]}),
                json!({"probe": "post", "url": "u", "status": 200, "allow_origin": null, "error": null}),
            ],
        );
        assert_eq!(
            summarize_evidence(cors, &pair),
            "no Allow-Origin on the preflight or the POST: consistent no-CORS posture"
        );
        let mut broken = pair.clone();
        broken.status = ProbeStatus::Broken;
        assert_eq!(
            summarize_evidence(cors, &broken),
            "preflight 204 allow-origin absent; post 200 allow-origin absent"
        );
        let dns = check_by_id("dns-aid").unwrap();
        let hit = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"name": "_agents.x", "resolver": "https://dns.google/resolve", "dns_status": 0, "answers": 2}),
            ],
        );
        assert_eq!(
            summarize_evidence(dns, &hit),
            "_agents.x: 2 record(s) via https://dns.google/resolve"
        );
        let miss = outcome(
            ProbeStatus::Absent,
            vec![json!({"name": "_agents.x", "resolver": "r", "dns_status": 3, "answers": 0})],
        );
        assert_eq!(summarize_evidence(dns, &miss), "no DNS-AID records");
        let webmcp = check_by_id("webmcp").unwrap();
        let marked = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/", "status": 200, "ok": true, "marker": "webmcp script asset"}),
            ],
        );
        assert_eq!(
            summarize_evidence(webmcp, &marked),
            "https://x/ -> 200 (webmcp script asset)"
        );
        let alias = check_by_id("mcp-card-legacy-aliases").unwrap();
        let redirected = outcome(
            ProbeStatus::Pass,
            vec![
                json!({"url": "https://x/.well-known/mcp/server-cards.json", "role": "alias", "status": 404, "alias_verdict": "n_a", "why": ["404 alias not published"]}),
                json!({"url": "https://x/.well-known/mcp.json", "role": "alias", "status": 301, "alias_verdict": "pass", "why": ["301 -> /.well-known/mcp/server-card.json"]}),
            ],
        );
        assert_eq!(
            summarize_evidence(alias, &redirected),
            "https://x/.well-known/mcp.json -> 301 (301 -> /.well-known/mcp/server-card.json)"
        );
    }

    #[test]
    fn the_links_row_names_the_link_that_decided_it() {
        let links = check_by_id("llms-txt-links").unwrap();
        let resolved =
            json!({"url": "https://x/a.md", "status": 200, "ok": true, "link_verdict": "pass"});
        let line = |status, item: Value| {
            summarize_evidence(links, &outcome(status, vec![resolved.clone(), item]))
        };
        assert_eq!(
            line(
                ProbeStatus::Absent,
                json!({"url": "https://x/b.md", "status": 404, "ok": false, "link_verdict": "absent"})
            ),
            "https://x/b.md -> 404"
        );
        assert_eq!(
            line(
                ProbeStatus::Noncompliant,
                json!({"url": "http://x/c.md", "blocked": "not https", "ok": false, "why": ["not https; anc sends no plaintext request"], "link_verdict": "noncompliant"})
            ),
            "http://x/c.md: not https; anc sends no plaintext request"
        );
        assert_eq!(
            line(
                ProbeStatus::Noncompliant,
                json!({"url": "https://x/d.md", "status": 301, "ok": false, "why": ["redirects to http; anc sends no plaintext request"], "link_verdict": "noncompliant"})
            ),
            "https://x/d.md -> 301 (redirects to http; anc sends no plaintext request)"
        );
        assert_eq!(
            line(
                ProbeStatus::Absent,
                json!({"url": "http://10.0.0.5/x.md", "blocked": "blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8", "ok": false, "link_verdict": "absent"})
            ),
            "http://10.0.0.5/x.md: blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8"
        );
        assert_eq!(
            line(
                ProbeStatus::Error,
                json!({"url": "https://x/e.md", "status": null, "error": "connection refused", "ok": false, "link_verdict": "error"})
            ),
            "https://x/e.md: connection refused"
        );
        assert_eq!(
            summarize_evidence(links, &outcome(ProbeStatus::Pass, vec![resolved.clone()])),
            "https://x/a.md -> 200"
        );
    }

    #[test]
    fn a_body_report_names_what_the_llms_txt_row_read() {
        for id in ["llms-txt-format", "llms-txt-when-to-use", "llms-txt-links"] {
            let check = check_by_id(id).unwrap();
            let line =
                |status, item: Value| summarize_evidence(check, &outcome(status, vec![item]));
            let report = |why: Value| json!({"url": "https://x/llms.txt", "ok": true, "why": why});
            assert_eq!(
                line(ProbeStatus::Pass, report(json!(["first", "second"]))),
                "https://x/llms.txt: first; second",
                "{id}"
            );
            assert_eq!(
                line(ProbeStatus::Absent, json!({"why": ["first", "second"]})),
                "first; second",
                "{id}"
            );
            for (status, generic) in [
                (json!(200), "https://x/llms.txt -> 200"),
                (Value::Null, "https://x/llms.txt -> error"),
            ] {
                let fetched =
                    json!({"url": "https://x/llms.txt", "status": status, "why": ["first"]});
                assert_eq!(line(ProbeStatus::Pass, fetched), generic, "{id}");
            }
            assert_eq!(
                line(ProbeStatus::Error, report(json!(["first"]))),
                "https://x/llms.txt -> error (first)",
                "{id}"
            );
            assert_eq!(
                line(ProbeStatus::Pass, report(json!([""]))),
                "https://x/llms.txt -> error",
                "{id}"
            );
        }
    }

    #[test]
    fn a_blocked_item_reads_its_reason_instead_of_a_status() {
        let scoped = check_by_id("llms-txt-scoped").unwrap();
        let blocked = outcome(
            ProbeStatus::Absent,
            vec![
                json!({"url": "http://10.0.0.5/docs/llms.txt", "blocked": "blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8"}),
            ],
        );
        assert_eq!(
            summarize_evidence(scoped, &blocked),
            "http://10.0.0.5/docs/llms.txt: blocked: ipv4 10.0.0.5 is in blocked range 10.0.0.0/8"
        );
    }
}
