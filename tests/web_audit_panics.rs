//! What a panic costs a web audit. A panic on any thread below a caller reaches
//! that caller as itself: a handler's `catch_unwind` makes it the row's error, and
//! the top of the run makes it the `panic` error. It never reads as a fetch that
//! failed, which would blame the target.

#![cfg(feature = "web")]

mod common;

use std::io::{self, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use agentnative::panics::panic_message;
use agentnative::web_audit::engine::api_targets::{ApiHostTarget, ApiTargets, HostAnchor};
use agentnative::web_audit::engine::site_pair::{ResolveSite, resolve_site};
use agentnative::web_audit::engine::{FetchHandle, RunInput, run_web_audit};
use agentnative::web_audit::handlers::api_hygiene::run_api_hygiene;
use agentnative::web_audit::handlers::cors_preflight::run_cors_preflight;
use agentnative::web_audit::handlers::default_handlers;
use agentnative::web_audit::headers::Headers;
use agentnative::web_audit::mock::{MockResponse, MockTransport};
use agentnative::web_audit::transport::{Request, Response, Transport, TransportError};
use common::corpus::{PublicResolver, load_cases, transport_for};
use common::handler_context::{check, context};
use common::panicking::{Panics, panic_through_the_memo};

#[test]
fn a_host_probe_that_panics_keeps_its_own_message() {
    let mut ctx = context(Arc::new(Panics));
    ctx.api_targets = Some(Arc::new(ApiTargets {
        descriptions: Vec::new(),
        hosts: vec![ApiHostTarget {
            origin: "https://api.example.com".to_string(),
            anchors: vec![HostAnchor {
                url: "https://api.example.com/v1".to_string(),
                description: "https://api.example.com/openapi.json".to_string(),
            }],
            declared: false,
            unmet: None,
            plaintext: None,
        }],
    }));
    let panic = catch_unwind(AssertUnwindSafe(|| {
        run_api_hygiene(check("rate-limit-headers"), &ctx)
    }))
    .expect_err("the transport panics");
    assert_eq!(panic_message(&*panic), "transport bug");
}

#[test]
fn a_panic_payload_reads_as_its_message() {
    let owned = catch_unwind(|| panic!("owned {}", 1)).unwrap_err();
    assert_eq!(panic_message(&*owned), "owned 1");
    let borrowed = catch_unwind(|| panic!("borrowed")).unwrap_err();
    assert_eq!(panic_message(&*borrowed), "borrowed");
    let other = catch_unwind(|| std::panic::panic_any(7u8)).unwrap_err();
    assert_eq!(panic_message(&*other), "a panic with no message");
}

struct PanicsOnRead;

impl Read for PanicsOnRead {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        panic!("body bug");
    }
}

struct PanickingBody;

impl Transport for PanickingBody {
    fn send(&self, _: &Request) -> Result<Response, TransportError> {
        Ok(Response {
            status: 200,
            headers: Headers::new(),
            body: Box::new(PanicsOnRead),
        })
    }
}

#[test]
fn a_panic_on_a_hop_thread_reaches_the_caller_as_itself() {
    let (panic, took) = panic_through_the_memo(Arc::new(Panics));
    assert_eq!(panic_message(&*panic), "transport bug");
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn a_panic_in_a_body_read_reaches_the_caller_as_itself() {
    let (panic, took) = panic_through_the_memo(Arc::new(PanickingBody));
    assert_eq!(panic_message(&*panic), "body bug");
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn a_panic_on_every_probe_ends_the_run_rather_than_calling_the_target_unreachable() {
    let fetch = FetchHandle::new(Arc::new(Panics), Arc::new(PublicResolver), "test-ua");
    let input = RunInput::new("https://example.com/", fetch, Arc::new(default_handlers()));
    let panic = catch_unwind(AssertUnwindSafe(|| run_web_audit(input)))
        .expect_err("the run ends in the panic");
    assert_eq!(panic_message(&*panic), "transport bug");
}

/// Answers every request but the audited host's `www` sibling, which panics.
struct PanicsForTheSibling;

impl Transport for PanicsForTheSibling {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        if request.url.starts_with("https://www.") {
            panic!("sibling bug");
        }
        Ok(Response {
            status: 200,
            headers: Headers::new(),
            body: Box::new(io::empty()),
        })
    }
}

#[test]
fn a_panic_probing_the_sibling_host_reaches_the_caller_rather_than_reading_as_no_sibling() {
    let fetch = FetchHandle::new(
        Arc::new(PanicsForTheSibling),
        Arc::new(PublicResolver),
        "test-ua",
    );
    let input = ResolveSite {
        fetch: &fetch,
        scheme: "https",
        domain: "example.com",
        timeout: Duration::from_secs(5),
        sibling_wait: Duration::from_secs(5),
        target_locality: None,
    };
    let panic = catch_unwind(AssertUnwindSafe(|| resolve_site(&input)))
        .expect_err("the sibling's panic reaches the caller");
    assert_eq!(panic_message(&*panic), "sibling bug");
}

#[test]
fn a_panic_probing_the_sibling_host_reaches_the_caller_when_the_root_redirects_to_http() {
    let transport = PanicsOn {
        inner: Arc::new(MockTransport::new(
            Vec::new(),
            MockResponse::ok(301, &[("location", "http://example.com/")], b""),
        )),
        method: "GET",
        host: "www.example.com",
    };
    let fetch = FetchHandle::new(Arc::new(transport), Arc::new(PublicResolver), "test-ua");
    let input = ResolveSite {
        fetch: &fetch,
        scheme: "https",
        domain: "example.com",
        timeout: Duration::from_secs(5),
        sibling_wait: Duration::from_secs(5),
        target_locality: None,
    };
    let panic = catch_unwind(AssertUnwindSafe(|| resolve_site(&input)))
        .expect_err("the sibling's panic reaches the caller");
    assert_eq!(panic_message(&*panic), "GET bug");
}

/// Answers as `inner` does, but panics on every `method` request to `host`.
struct PanicsOn {
    inner: Arc<dyn Transport + Send + Sync>,
    method: &'static str,
    host: &'static str,
}

impl Transport for PanicsOn {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let url = url::Url::parse(&request.url).expect("an absolute URL");
        if request.method == self.method && url.host_str() == Some(self.host) {
            panic!("{} bug", self.method);
        }
        self.inner.send(request)
    }
}

fn answers_html() -> Arc<dyn Transport + Send + Sync> {
    let html = MockResponse::ok(200, &[("content-type", "text/html")], b"<html></html>");
    Arc::new(MockTransport::new(Vec::new(), html))
}

/// A run at `target` through `transport`, and the panic it ended in.
fn run_ending_in_a_panic(
    target: &str,
    transport: PanicsOn,
    follow_declarations: bool,
) -> Box<dyn std::any::Any + Send> {
    let fetch = FetchHandle::new(Arc::new(transport), Arc::new(PublicResolver), "test-ua");
    let mut input = RunInput::new(target, fetch, Arc::new(default_handlers()));
    input.follow_declarations = follow_declarations;
    input.per_check_timeout = Duration::from_secs(2);
    input.per_audit_deadline = Duration::from_secs(20);
    catch_unwind(AssertUnwindSafe(|| run_web_audit(input)))
        .map(|_| ())
        .expect_err("the panic reaches the caller")
}

#[test]
fn a_preflight_that_panics_reaches_the_handler_as_itself() {
    let mut ctx = context(Arc::new(PanicsOn {
        inner: answers_html(),
        method: "OPTIONS",
        host: "example.com",
    }));
    ctx.mcp_endpoint = Some("https://example.com/mcp".to_string());
    let panic = catch_unwind(AssertUnwindSafe(|| {
        run_cors_preflight(check("mcp-cors-preflight"), &ctx)
    }))
    .map(|_| ())
    .expect_err("the panic reaches the caller");
    assert_eq!(panic_message(&*panic), "OPTIONS bug");
}

#[test]
fn a_discovery_post_that_panics_ends_the_run_rather_than_reading_as_no_endpoint() {
    let transport = PanicsOn {
        inner: answers_html(),
        method: "POST",
        host: "example.com",
    };
    let panic = run_ending_in_a_panic("https://example.com/", transport, true);
    assert_eq!(panic_message(&*panic), "POST bug");
}

#[test]
fn a_follow_read_that_panics_ends_the_run_rather_than_reading_as_a_failed_fetch() {
    let case = load_cases()
        .into_iter()
        .find(|c| c.name == "follow-card-admit")
        .expect("the corpus has follow-card-admit");
    let transport = PanicsOn {
        inner: transport_for(&case.scenario),
        method: "GET",
        host: "mcp.example.net",
    };
    let panic = run_ending_in_a_panic(
        &case.scenario.target,
        transport,
        case.scenario.follow_declarations,
    );
    assert_eq!(panic_message(&*panic), "GET bug");
}
