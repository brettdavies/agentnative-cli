//! Declared hosts end to end, over the corpus's recorded exchanges and the
//! real handlers: a POST is never replayed across origins, an endpoint on a
//! declared host receives a wire probe only after its own host confirms it,
//! and a probe of a confirmed endpoint takes no redirect.

#![cfg(feature = "web")]

mod common;

use std::sync::Arc;

use agentnative::web_audit::engine::{RunOutcome, RunReport};
use agentnative::web_audit::handlers::default_handlers;
use agentnative::web_audit::scorecard::{NaReason, ScorecardStatus, to_wire_json};
use common::corpus::{
    Case, Exchange, Recorded, RecordedRequest, load_cases, replay_on, transport_for,
};
use serde_json::{Map, Value};

const DECLARED: &str = "https://mcp.example.net/mcp";
const ELSEWHERE: &str = "https://elsewhere.example.org/mcp";

fn case(name: &str) -> Case {
    load_cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("the corpus has {name}"))
}

fn complete(outcome: RunOutcome) -> RunReport {
    match outcome {
        RunOutcome::Complete(report) => *report,
        RunOutcome::Unreachable { reason, .. } => panic!("unreachable: {reason}"),
    }
}

fn sent_to(requests: &[agentnative::web_audit::transport::Request], host: &str) -> Vec<String> {
    requests
        .iter()
        .filter(|r| url::Url::parse(&r.url).is_ok_and(|u| u.host_str() == Some(host)))
        .map(|r| format!("{} {}", r.method, r.url))
        .collect()
}

#[test]
fn a_post_redirected_off_the_audited_origin_is_not_replayed_to_an_unconfirmed_host() {
    let case = case("follow-own-redirect-refused");
    let transport = transport_for(&case.scenario);
    let report = complete(replay_on(
        &case.scenario,
        Arc::new(default_handlers()),
        transport.clone(),
    ));
    let reached = sent_to(&transport.requests(), "mcp.example.net");
    assert!(
        reached
            .iter()
            .all(|r| !r.starts_with("POST") && !r.starts_with("OPTIONS")),
        "no POST or OPTIONS reaches the host that confirmed nothing: {reached:?}"
    );
    let initialize = report
        .results
        .iter()
        .find(|r| r.check.id == "mcp-initialize")
        .expect("the initialize row");
    assert_eq!(initialize.na_reason, Some(NaReason::ReciprocityRefused));
    assert_eq!(initialize.evidence, DECLARED);
}

#[test]
fn a_probe_of_a_confirmed_endpoint_takes_no_redirect() {
    let mut case = case("follow-card-admit");
    let mut headers = Map::new();
    headers.insert("location".into(), Value::String(ELSEWHERE.into()));
    case.scenario.exchanges.insert(
        0,
        Exchange {
            request: RecordedRequest {
                method: "POST".into(),
                url: DECLARED.into(),
                headers: Map::new(),
                body_json_method: None,
                body_contains: None,
            },
            response: Recorded::Response {
                status: 307,
                headers,
                body: String::new(),
            },
        },
    );
    let transport = transport_for(&case.scenario);
    let report = complete(replay_on(
        &case.scenario,
        Arc::new(default_handlers()),
        transport.clone(),
    ));
    assert_eq!(report.scorecard.mcp_endpoint.as_deref(), Some(DECLARED));
    assert_eq!(
        sent_to(&transport.requests(), "elsewhere.example.org"),
        Vec::<String>::new()
    );
    let initialize = report
        .results
        .iter()
        .find(|r| r.check.id == "mcp-initialize")
        .expect("the initialize row");
    assert_ne!(initialize.status, ScorecardStatus::Pass);
    let refused = format!("redirect refused: 307 to {ELSEWHERE}");
    assert!(
        initialize
            .raw_evidence
            .iter()
            .any(|item| item.get("error").and_then(Value::as_str) == Some(refused.as_str())),
        "the probe reads the redirect as refused: {:?}",
        initialize.raw_evidence
    );
}

/// On a folded pair both hosts are the audited site: a card read at `www.`
/// that names an MCP endpoint on the bare host names the site's own
/// endpoint, which is probed as the target rather than followed as a
/// declared host.
#[test]
fn a_folded_pair_takes_an_endpoint_on_its_other_host_as_its_own() {
    let mut case = case("pair-apex-folds-to-www");
    let www = "https://www.example.com/mcp";
    let bare = "https://example.com/mcp";
    for exchange in &mut case.scenario.exchanges {
        if exchange.request.url == www {
            exchange.request.url = bare.to_string();
        }
        if let Recorded::Response { body, .. } = &mut exchange.response {
            *body = body.replace(&format!("\"{www}\""), &format!("\"{bare}\""));
        }
    }
    let transport = transport_for(&case.scenario);
    let report = complete(replay_on(
        &case.scenario,
        Arc::new(default_handlers()),
        transport.clone(),
    ));
    assert_eq!(
        report.scorecard.site_hosts.as_deref(),
        Some(["example.com".to_string(), "www.example.com".to_string()].as_slice())
    );
    assert_eq!(report.scorecard.mcp_endpoint.as_deref(), Some(bare));
    assert!(
        report.scorecard.declared_hosts.is_empty(),
        "{:?}",
        report.scorecard.declared_hosts
    );
    let initialize = report
        .results
        .iter()
        .find(|r| r.check.id == "mcp-initialize")
        .expect("an mcp-initialize row");
    assert_eq!(initialize.status, ScorecardStatus::Pass, "{initialize:?}");
}

/// Past five entries that were neither followed, requested, nor named by a
/// row, the stored trail stops and the scorecard counts the rest, right
/// after the trail. The api-catalog here anchors six more `http` hosts,
/// none requested; the trail lists a catalog's anchors before its
/// descriptions, as the site's `api-anchor-hosts` golden does.
#[test]
fn a_trail_past_five_unnamed_entries_is_stored_short_and_counts_the_rest() {
    let mut case = case("follow-http-declarations");
    let catalog = "https://example.com/.well-known/api-catalog";
    let mut linkset = vec![serde_json::json!({
        "anchor": "http://api.example.net/",
        "service-desc": [{"href": "http://api.example.net/openapi.json", "type": "application/openapi+json"}]
    })];
    linkset.extend(
        (1..=6).map(|i| serde_json::json!({"anchor": format!("http://api{i}.example.net/")})),
    );
    let exchange = case
        .scenario
        .exchanges
        .iter_mut()
        .find(|e| e.request.url == catalog)
        .expect("the api-catalog exchange");
    let Recorded::Response { body, .. } = &mut exchange.response else {
        panic!("the api-catalog answers");
    };
    *body = serde_json::json!({ "linkset": linkset }).to_string();

    let transport = transport_for(&case.scenario);
    let report = complete(replay_on(
        &case.scenario,
        Arc::new(default_handlers()),
        transport,
    ));
    let kept: Vec<&str> = report
        .scorecard
        .declared_hosts
        .iter()
        .map(|e| e.get("url").and_then(Value::as_str).unwrap_or_default())
        .collect();
    assert_eq!(
        kept,
        [
            "https://mcp.example.org/mcp",
            "http://mcp.example.net/mcp",
            "http://api.example.net/",
            "http://api1.example.net/",
            "http://api2.example.net/",
            "http://api3.example.net/",
        ]
    );
    assert_eq!(report.scorecard.declared_hosts_omitted, Some(4));
    let wire: Value = serde_json::from_str(&to_wire_json(&report.scorecard)).unwrap();
    let keys: Vec<&String> = wire.as_object().unwrap().keys().collect();
    let trail = keys.iter().position(|k| *k == "declared_hosts").unwrap();
    assert_eq!(keys[trail + 1], "declared_hosts_omitted");
}
