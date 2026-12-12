//! The `ard` check against the site's own engine. Each case serves the two
//! ARD manifest locations; the engine must give the `ard` row, the manifest
//! items of `mcp_discovery`, and `mcp_endpoint` exactly as the site's corpus
//! runner (`runScenario` in its `scripts/web-audit/conformance-corpus.ts`)
//! gave them for the same exchanges at the vendored `SITE_SHA`. The site's
//! corpus covers a valid manifest at each location, the representative-query
//! advisory, and the required-field, identifier, and two-locator failures;
//! these cases cover the rest of the grading, the record and row ordering,
//! and the evidence cap.

#![cfg(feature = "web")]

mod common;

use std::sync::Arc;

use agentnative::web_audit::engine::RunOutcome;
use agentnative::web_audit::handlers::assert::compiled;
use agentnative::web_audit::handlers::default_handlers;
use agentnative::web_audit::registry::check_by_id;
use agentnative::web_audit::scorecard::to_wire_json;
use common::corpus::{Scenario, replay};
use serde_json::{Value, json};

/// A manifest location's answer: status, content type, and body, or `None`
/// for the corpus's unmatched 404. `PAD` in a body stands for 300,000 `x`
/// characters, which carry it past the 256 KiB read cap.
type Answer = Option<(u16, &'static str, &'static str)>;

struct Case {
    name: &'static str,
    description: &'static str,
    ard: Answer,
    legacy: Answer,
    /// The site's `{row, manifests, endpoint}` for these exchanges.
    site: &'static str,
}

const ROOT_BODY: &str = "<!doctype html><html lang=\"en\"><head><title>Example</title></head><body><p>Example.</p></body></html>";

fn exchange(path: &str, (status, content_type, body): (u16, &str, &str)) -> Value {
    json!({
        "request": { "method": "GET", "url": format!("https://example.com{path}") },
        "response": {
            "status": status,
            "headers": { "content-type": content_type },
            "body": body.replace("PAD", &"x".repeat(300_000)),
        },
    })
}

fn scenario(case: &Case) -> Scenario {
    let mut exchanges = vec![exchange("/", (200, "text/html; charset=utf-8", ROOT_BODY))];
    for (path, answer) in [
        ("/.well-known/ard.json", case.ard),
        ("/.well-known/ai-catalog.json", case.legacy),
    ] {
        exchanges.extend(answer.map(|a| exchange(path, a)));
    }
    serde_json::from_value(json!({
        "description": case.description,
        "covers": ["ard"],
        "target": "https://example.com/",
        "site_type": null,
        "spec_version": "0.0.0-corpus",
        "unmatched": {
            "status": 404,
            "headers": { "content-type": "text/html; charset=utf-8" },
            "body": "<html><body><h1>Not found</h1></body></html>",
        },
        "allow_unmatched": true,
        "exchanges": exchanges,
    }))
    .expect("a corpus scenario")
}

fn observed(case: &Case) -> Value {
    let RunOutcome::Complete(report) = replay(&scenario(case), Arc::new(default_handlers())) else {
        panic!("{}: the target read as unreachable", case.name);
    };
    let card: Value = serde_json::from_str(&to_wire_json(&report.scorecard)).expect("wire JSON");
    let manifests: Vec<&Value> = card["mcp_discovery"]
        .as_array()
        .expect("mcp_discovery")
        .iter()
        .filter(|d| {
            d["source"].as_str().is_some_and(|s| {
                s.starts_with("/.well-known/ard.json")
                    || s.starts_with("/.well-known/ai-catalog.json")
            })
        })
        .collect();
    json!({
        "row": card["results"].as_array().expect("results").iter().find(|r| r["id"] == "ard"),
        "manifests": manifests,
        "endpoint": card["mcp_endpoint"],
    })
}

const CASES: &[Case] = &[
    Case {
        name: "absent-at-both",
        description: "nothing at either location",
        ard: None,
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"n_a","na_reason":"optional-absent","evidence":"https://example.com/.well-known/ard.json -> 404","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":404},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "ai-catalog-media-type",
        description: "ard.json answers application/ai-catalog+json",
        ard: Some((
            200,
            "application/ai-catalog+json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","evidence":"https://example.com/.well-known/ard.json -> 200","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "broken-beside-valid-legacy",
        description: "ard.json is a JSON object missing a required field, beside a valid legacy manifest: the row is broken and names the legacy manifest, and discovery reads the ard.json entries",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-b","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-b","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-b"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] missing required field displayName; a valid manifest is published at the legacy location https://example.com/.well-known/ai-catalog.json)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":200,"shape":"ard"},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "broken-legacy-only",
        description: "only the legacy location answers, with a manifest missing a required field",
        ard: None,
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ai-catalog.json -> 200 (entries[0] missing required field displayName)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","status":404},{"source":"/.well-known/ai-catalog.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "entries-mistyped",
        description: "entries is an object",
        ard: Some((200, "application/json", r#"{"entries":{}}"#)),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries is not array)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"unrecognized"},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "evidence-cap",
        description: "seven problems across four entries: the evidence names five and counts the rest",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}},{"identifier":"urn:other:x","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"]},{"identifier":"urn:air:example.com:mcp:mcp-c","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-c","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-c"}]},"url":"https://example.com/c.json"},{"identifier":"urn:other:y","displayName":"Server mcp-d","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"url":"relative"}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] missing required fields displayName, type; entries[1] identifier is not an ARD URN (urn:air:<publisher>:<name>); entries[1] carries neither url nor data; exactly one is required; entries[2] missing required fields displayName, type; entries[2] carries both url and data; exactly one is required; and 2 more)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/1","note":"manifest entry names no card url or data"}],"endpoint":null}"#,
    },
    Case {
        name: "fields-mistyped",
        description: "entry fields of the wrong JSON type, and an entry that is not an object",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":5,"displayName":["A"],"type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":[1]},"entry"]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] identifier is not string; entries[0] displayName is not string; entries[0] data is not object; entries[1] is not an object)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0","note":"manifest entry names no card url or data"}],"endpoint":null}"#,
    },
    Case {
        name: "html-beside-valid-legacy",
        description: "ard.json answers HTML beside a valid legacy manifest: the legacy manifest is scored with the superseded advisory",
        ard: Some((
            200,
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body><p>Not a manifest.</p></body></html>"#,
        )),
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-b","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-b","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-b"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"superseded","evidence":"https://example.com/.well-known/ai-catalog.json -> 200","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","status":200,"shape":"unparseable"},{"source":"/.well-known/ai-catalog.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-b"}],"endpoint":"https://example.com/mcp-b"}"#,
    },
    Case {
        name: "identifier-astral",
        description: "an identifier ending in an astral-plane character",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:agent\ud83d\ude00","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] identifier is not an ARD URN (urn:air:<publisher>:<name>))","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "identifier-non-ascii",
        description: "an identifier with a non-ASCII publisher",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:ex\u00e4mple.com:agent","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] identifier is not an ARD URN (urn:air:<publisher>:<name>))","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "legacy-html-only",
        description: "only the legacy location answers 200, with an HTML page: it is no manifest, and the row reads ard.json's 404",
        ard: None,
        legacy: Some((
            200,
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body><p>Not a manifest.</p></body></html>"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"n_a","na_reason":"optional-absent","evidence":"https://example.com/.well-known/ard.json -> 404","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":404},{"source":"/.well-known/ai-catalog.json","status":200,"shape":"unparseable"}],"endpoint":null}"#,
    },
    Case {
        name: "legacy-queries-advisory",
        description: "a legacy-only manifest whose entry carries one representativeQuery: superseded is the advisory",
        ard: None,
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-b","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["only one"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-b","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-b"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"superseded","evidence":"https://example.com/.well-known/ai-catalog.json -> 200 (entries[0] carries 1 representativeQueries; 2 to 5 are recommended)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","status":404},{"source":"/.well-known/ai-catalog.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-b"}],"endpoint":"https://example.com/mcp-b"}"#,
    },
    Case {
        name: "legacy-unparseable-only",
        description: "only the legacy location answers, with a JSON content type and a body that does not parse: it is scored and reads broken",
        ard: None,
        legacy: Some((200, "application/json", r#"{not json"#)),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ai-catalog.json -> 200 (the manifest is not a JSON object)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","status":404},{"source":"/.well-known/ai-catalog.json","document":"ard","status":200,"shape":"unparseable"}],"endpoint":null}"#,
    },
    Case {
        name: "manifest-not-object",
        description: "the manifest is a JSON array",
        ard: Some((200, "application/json", r#"[]"#)),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (the manifest is not a JSON object)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"unparseable"},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "neither-locator",
        description: "an entry with neither url nor data",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"]}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] carries neither url nor data; exactly one is required)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0","note":"manifest entry names no card url or data"}],"endpoint":null}"#,
    },
    Case {
        name: "queries-cap",
        description: "eight entries with no representativeQueries: the evidence names five notes and counts the rest",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-0","displayName":"Server mcp-0","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-0","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-0"}]}},{"identifier":"urn:air:example.com:mcp:mcp-1","displayName":"Server mcp-1","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-1","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-1"}]}},{"identifier":"urn:air:example.com:mcp:mcp-2","displayName":"Server mcp-2","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-2","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-2"}]}},{"identifier":"urn:air:example.com:mcp:mcp-3","displayName":"Server mcp-3","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-3","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-3"}]}},{"identifier":"urn:air:example.com:mcp:mcp-4","displayName":"Server mcp-4","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-4","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-4"}]}},{"identifier":"urn:air:example.com:mcp:mcp-5","displayName":"Server mcp-5","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-5","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-5"}]}},{"identifier":"urn:air:example.com:mcp:mcp-6","displayName":"Server mcp-6","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-6","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-6"}]}},{"identifier":"urn:air:example.com:mcp:mcp-7","displayName":"Server mcp-7","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-7","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-7"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"representative-queries","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] carries no representativeQueries; 2 to 5 are recommended; entries[1] carries no representativeQueries; 2 to 5 are recommended; entries[2] carries no representativeQueries; 2 to 5 are recommended; entries[3] carries no representativeQueries; 2 to 5 are recommended; entries[4] carries no representativeQueries; 2 to 5 are recommended; and 3 more)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-0"},{"source":"/.well-known/ard.json#/entries/1/data","shape":"sep-2127","endpoint":"https://example.com/mcp-1"},{"source":"/.well-known/ard.json#/entries/2/data","shape":"sep-2127","endpoint":"https://example.com/mcp-2"},{"source":"/.well-known/ard.json#/entries/3/data","shape":"sep-2127","endpoint":"https://example.com/mcp-3"}],"endpoint":"https://example.com/mcp-0"}"#,
    },
    Case {
        name: "queries-missing",
        description: "an entry with no representativeQueries",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"representative-queries","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] carries no representativeQueries; 2 to 5 are recommended)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "queries-mistyped",
        description: "an entry whose representativeQueries is a string",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":"find","data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"representative-queries","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] representativeQueries is not an array of strings)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "queries-too-many",
        description: "an entry with six representativeQueries",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["query 0","query 1","query 2","query 3","query 4","query 5"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","advisory":"representative-queries","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] carries 6 representativeQueries; 2 to 5 are recommended)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
    Case {
        name: "server-error-current",
        description: "ard.json answers 500 and the legacy location 404",
        ard: Some((500, "text/plain", r#"oops"#)),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 500","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":500},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "truncated-current",
        description: "ard.json is longer than the 256 KiB read cap",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]},"description":"PAD"}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (the manifest was cut at the 256 KiB read cap)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"truncated":true,"shape":"unparseable"},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "unparseable-beside-valid-legacy",
        description: "ard.json claims JSON but does not parse, beside a valid legacy manifest: the row is broken and names the legacy manifest, and discovery reads the legacy entries",
        ard: Some((200, "application/json", r#"{not json"#)),
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-b","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-b","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-b"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (the manifest is not a JSON object; a valid manifest is published at the legacy location https://example.com/.well-known/ai-catalog.json)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"unparseable"},{"source":"/.well-known/ai-catalog.json","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-b"}],"endpoint":"https://example.com/mcp-b"}"#,
    },
    Case {
        name: "unparseable-current",
        description: "ard.json claims JSON and is cut short",
        ard: Some((200, "application/json", r#"{"entries":["#)),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (the manifest is not a JSON object)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"unparseable"},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "url-mistyped",
        description: "an entry whose url is a number",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"url":7}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] url is not string)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404},{"source":"/.well-known/ard.json#/entries/0","note":"manifest entry names no card url or data"}],"endpoint":null}"#,
    },
    Case {
        name: "url-not-absolute",
        description: "an entry whose url is not an absolute URI",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"url":"/cards/a.json"}]}"#,
        )),
        legacy: None,
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"broken","evidence":"https://example.com/.well-known/ard.json -> 200 (entries[0] url is not an absolute URI)","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":404}],"endpoint":null}"#,
    },
    Case {
        name: "valid-current-beside-legacy",
        description: "a valid manifest at ard.json and another at the legacy location: ard.json is scored and its entries discovered",
        ard: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-a","displayName":"Server mcp-a","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-a","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-a"}]}}]}"#,
        )),
        legacy: Some((
            200,
            "application/json",
            r#"{"entries":[{"identifier":"urn:air:example.com:mcp:mcp-b","displayName":"Server mcp-b","type":"application/mcp-server-card+json","representativeQueries":["find an example","list the examples"],"data":{"$schema":"https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json","name":"com.example/mcp-b","version":"1.0.0","description":"Example MCP server","remotes":[{"type":"streamable-http","url":"https://example.com/mcp-b"}]}}]}"#,
        )),
        site: r#"{"row":{"id":"ard","label":"/.well-known/ard.json published (ARD v0.91)","category":"agent-discovery-auth","group":"P8","layer":"web","keyword":"may","tier":"optional","principle":"P8","status":"pass","evidence":"https://example.com/.well-known/ard.json -> 200","hosts":[{"host":"example.com"}],"host":"example.com"},"manifests":[{"source":"/.well-known/ard.json","document":"ard","status":200,"shape":"ard"},{"source":"/.well-known/ai-catalog.json","status":200,"shape":"ard"},{"source":"/.well-known/ard.json#/entries/0/data","document":"server-card","shape":"sep-2127","endpoint":"https://example.com/mcp-a"}],"endpoint":"https://example.com/mcp-a"}"#,
    },
];

#[test]
fn every_manifest_case_reproduces_the_site() {
    let failures: Vec<String> = CASES
        .iter()
        .filter_map(|case| {
            let site: Value = serde_json::from_str(case.site).expect("site JSON");
            let ours = observed(case);
            (ours != site).then(|| {
                format!(
                    "{} ({})\n  site: {site}\n  ours: {ours}",
                    case.name, case.description
                )
            })
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The identifier pattern the table below was derived from.
const SITE_IDENTIFIER_PATTERN: &str = "^urn:air:[a-zA-Z0-9.-]+:(?:[a-zA-Z0-9._~!$&'()*+,;=@/-]|%[0-9a-fA-F]{2})+(:(?:[a-zA-Z0-9._~!$&'()*+,;=@/-]|%[0-9a-fA-F]{2})+)?$";

/// Each identifier and whether the site's `new RegExp(pattern, 'u').test()`
/// accepts it.
const IDENTIFIERS: &[(&str, bool)] = &[
    ("urn:air:example.com:agent", true),
    ("urn:air:example.com:agent:mcp", true),
    ("urn:air:example.com:path/to~it(1)", true),
    ("urn:air:example.com:caf%C3%A9", true),
    ("urn:air:example.com:bad%zz", false),
    ("urn:air:example.com:a:b:c", false),
    ("urn:air:example.com:", false),
    ("urn:air::agent", false),
    ("urn:AIR:example.com:agent", false),
    ("urn:air:example.com:agent\n", false),
    (" urn:air:example.com:agent", false),
    ("urn:air:ex\u{E4}mple.com:agent", false),
    ("urn:air:example.com:caf\u{E9}", false),
    ("urn:air:example.com:agent\u{1F600}", false),
    ("urn:air:example.com:\u{212A}", false),
    ("urn:air:example.com:\u{FF41}gent", false),
    ("https://example.com/agent", false),
];

#[test]
fn the_identifier_pattern_accepts_what_the_sites_u_flag_regexp_accepts() {
    let check = check_by_id("ard").expect("the ard check");
    let source = check
        .pattern("identifier_pattern")
        .expect("identifier_pattern");
    assert_eq!(
        (source.source, source.flags),
        (SITE_IDENTIFIER_PATTERN, "u"),
        "the vendored pattern moved; rederive IDENTIFIERS from the site"
    );
    let pattern = compiled(check, "identifier_pattern").expect("compiled");
    let wrong: Vec<String> = IDENTIFIERS
        .iter()
        .filter(|(id, site)| pattern.is_match(id) != *site)
        .map(|(id, site)| format!("{id:?}: site {site}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
