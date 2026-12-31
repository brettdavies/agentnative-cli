//! One audit's names resolve once: the address the locality rules classified
//! is the address the connection uses, whatever a later lookup would answer.

#![cfg(feature = "web")]

mod common;

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agentnative::web_audit::audit_resolver::{AuditResolver, ConnectResolver};
use agentnative::web_audit::engine::FetchHandle;
use agentnative::web_audit::engine::site_pair::{ResolveSite, resolve_site};
use agentnative::web_audit::fetch::redirect::{validate_hop, validate_target};
use agentnative::web_audit::fetch::trust::{TrustClass, TrustConfig, load_ca_file};
use agentnative::web_audit::fetch::{FetchInit, FetchOptions, Fetcher};
use agentnative::web_audit::locality::{Locality, Resolver, classify_host};
use agentnative::web_audit::mock::{MockResponse, MockRule, MockTransport};
use agentnative::web_audit::transport::{
    Request, Response, Transport, TransportError, UreqTransport,
};
use common::RawResponse;
use ureq::Timeout;
use ureq::config::Config;
use ureq::unversioned::resolver::Resolver as _;
use ureq::unversioned::transport::{NextTimeout, time};

const UA: &str = "anc-web-audit-test/0 (+https://anc.dev/audit)";
const PUBLIC: &str = "93.184.216.34";
const METADATA: &str = "169.254.169.254";
const LOOPBACK: &str = "127.0.0.1";

/// A name's answers in lookup order; the last repeats. An unknown name fails.
#[derive(Default)]
struct Script {
    answers: HashMap<&'static str, Vec<Vec<IpAddr>>>,
    lookups: Mutex<HashMap<String, usize>>,
}

impl Script {
    fn answering(mut self, name: &'static str, answers: &[&[&str]]) -> Self {
        let parsed = answers
            .iter()
            .map(|addrs| addrs.iter().map(|a| a.parse().unwrap()).collect())
            .collect();
        self.answers.insert(name, parsed);
        self
    }

    fn lookups(&self, name: &str) -> usize {
        self.lookups.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}

impl Resolver for Script {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let seen = {
            let mut lookups = self.lookups.lock().unwrap();
            let count = lookups.entry(host.to_string()).or_insert(0);
            *count += 1;
            *count - 1
        };
        match self.answers.get(host) {
            Some(answers) => Ok(answers[seen.min(answers.len() - 1)].clone()),
            None => Err(format!("no such host: {host}")),
        }
    }
}

/// The script, and the one resolver a transport and its classifier share.
fn audit(script: Script) -> (Arc<Script>, Arc<AuditResolver>) {
    let script = Arc::new(script);
    let resolver = Arc::new(AuditResolver::new(script.clone()));
    (script, resolver)
}

fn transport(resolver: &Arc<AuditResolver>) -> UreqTransport {
    UreqTransport::with_resolver(UA, None, TrustConfig::default(), Arc::clone(resolver))
}

/// A transport that asks the connection's resolver, as a production transport's
/// agents do, which addresses each request would be dialed at, records them, and
/// dials none: a test whose first answer is a public address stays off the network.
struct DialRecorder {
    connect: ConnectResolver,
    dialed: Mutex<Vec<(String, Vec<SocketAddr>)>>,
}

impl DialRecorder {
    fn new(resolver: &Arc<AuditResolver>) -> Self {
        DialRecorder {
            connect: ConnectResolver(Arc::clone(resolver)),
            dialed: Mutex::default(),
        }
    }

    /// The addresses requests for `host` were to be dialed at, in request order.
    fn dialed(&self, host: &str) -> Vec<SocketAddr> {
        let dialed = self.dialed.lock().unwrap();
        dialed
            .iter()
            .filter(|(h, _)| h == host)
            .flat_map(|(_, addrs)| addrs.iter().copied())
            .collect()
    }
}

impl Transport for DialRecorder {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let uri: ureq::http::Uri = request.url.parse().expect("a request URL");
        let host = uri.host().unwrap_or_default().to_string();
        let timeout = NextTimeout {
            after: time::Duration::Exact(request.timeout),
            reason: Timeout::Global,
            ..NextTimeout::default()
        };
        let addrs = self
            .connect
            .resolve(&uri, &Config::default(), timeout)
            .map_err(|e| TransportError::Network(e.to_string()))?;
        self.dialed
            .lock()
            .unwrap()
            .push((host, addrs.iter().copied().collect()));
        Err(TransportError::Verbatim(
            "dialing is refused here".to_string(),
        ))
    }
}

/// The request production sends for a host classed local: it goes through the
/// transport's local agent.
fn local_get(url: String, timeout: Duration) -> Request {
    Request {
        trust: TrustClass::Local,
        ..plain_get(url, timeout)
    }
}

fn plain_get(url: String, timeout: Duration) -> Request {
    Request {
        method: "GET".to_string(),
        url,
        headers: Vec::new(),
        body: None,
        timeout,
        via_proxy: false,
        trust: TrustClass::Public,
    }
}

#[test]
fn a_second_lookup_cannot_change_a_names_class() {
    let (script, resolver) =
        audit(Script::default().answering("rebind.example", &[&[PUBLIC], &[METADATA]]));
    for _ in 0..3 {
        assert_eq!(
            classify_host("rebind.example", &*resolver).unwrap(),
            Locality::Public
        );
    }
    assert_eq!(script.lookups("rebind.example"), 1);
}

#[test]
fn a_connection_goes_to_the_address_its_name_was_classified_by() {
    let origin = common::spawn(|_| RawResponse::new(200, &[], b"classified"));
    let (script, resolver) =
        audit(Script::default().answering("pinned.example", &[&[LOOPBACK], &[PUBLIC]]));
    assert_eq!(
        classify_host("pinned.example", &*resolver).unwrap(),
        Locality::Local
    );
    let url = format!("http://pinned.example:{}/", origin.addr.port());
    let response = transport(&resolver)
        .send(&local_get(url, Duration::from_secs(5)))
        .expect("the classified address answers");
    assert_eq!(response.status, 200);
    assert_eq!(origin.hits().len(), 1);
    assert_eq!(script.lookups("pinned.example"), 1);
}

#[test]
fn a_classification_and_a_connection_share_one_lookup_however_the_name_is_spelled() {
    let origin = common::spawn(|_| RawResponse::new(200, &[], b"classified"));
    let (script, resolver) =
        audit(Script::default().answering("pinned.example", &[&[LOOPBACK], &[PUBLIC]]));
    assert_eq!(
        classify_host("Pinned.EXAMPLE.", &*resolver).unwrap(),
        Locality::Local
    );
    let url = format!("http://pinned.example.:{}/", origin.addr.port());
    let response = transport(&resolver)
        .send(&plain_get(url, Duration::from_secs(5)))
        .expect("the classified address answers");
    assert_eq!(response.status, 200);
    assert_eq!(script.lookups("pinned.example"), 1);
}

#[test]
fn a_name_classified_public_never_connects_to_a_private_second_answer() {
    let origin = common::spawn(|_| RawResponse::new(200, &[], b"private"));
    let (script, resolver) =
        audit(Script::default().answering("rebind.example", &[&[PUBLIC], &[LOOPBACK]]));
    assert_eq!(
        classify_host("rebind.example", &*resolver).unwrap(),
        Locality::Public
    );
    let port = origin.addr.port();
    let dials = DialRecorder::new(&resolver);
    let _ = dials.send(&plain_get(
        format!("http://rebind.example:{port}/"),
        Duration::from_millis(300),
    ));
    assert_eq!(
        dials.dialed("rebind.example"),
        vec![SocketAddr::new(PUBLIC.parse().unwrap(), port)],
        "the connection is dialed at the classified public address"
    );
    assert!(
        origin.hits().is_empty(),
        "the private second answer must never be contacted"
    );
    assert_eq!(script.lookups("rebind.example"), 1);
}

// The www/apex sibling is a host the operator did not name, classed and then
// requested on its own thread; the same lookup has to carry from one to the other.
#[test]
fn a_sibling_classified_public_never_connects_to_a_private_second_answer() {
    let rebound = std::net::TcpListener::bind((LOOPBACK, 0)).expect("bind loopback");
    rebound.set_nonblocking(true).unwrap();
    let port = rebound.local_addr().unwrap().port();
    let (script, resolver) = audit(
        Script::default()
            .answering("apex.example", &[&[PUBLIC]])
            .answering("www.apex.example", &[&[PUBLIC], &[LOOPBACK]]),
    );
    let dials = Arc::new(DialRecorder::new(&resolver));
    let fetch = FetchHandle::new(dials.clone(), resolver.clone(), UA);
    let domain = format!("apex.example:{port}");
    resolve_site(&ResolveSite {
        fetch: &fetch,
        scheme: "https",
        domain: &domain,
        timeout: Duration::from_millis(300),
        sibling_wait: Duration::from_secs(2),
        target_locality: Some(Locality::Public),
    });
    assert_eq!(
        dials.dialed("www.apex.example"),
        vec![SocketAddr::new(PUBLIC.parse().unwrap(), port)],
        "the sibling is dialed at the address its class came from"
    );
    assert!(
        rebound.accept().is_err(),
        "the sibling's private second answer must never be contacted"
    );
    assert_eq!(script.lookups("www.apex.example"), 1);
}

#[test]
fn a_redirect_within_a_name_keeps_the_class_that_name_was_classified_as() {
    let (script, resolver) =
        audit(Script::default().answering("rebind.example", &[&[PUBLIC], &[METADATA]]));
    let mock = MockTransport::new(
        vec![
            MockRule::new("GET", "https://rebind.example/").response(MockResponse::ok(
                302,
                &[("location", "/next")],
                b"",
            )),
            MockRule::new("GET", "https://rebind.example/next").response(MockResponse::ok(
                200,
                &[],
                b"landed",
            )),
        ],
        MockResponse::error("connection refused"),
    );
    let response = Fetcher::new(&mock, &*resolver, UA).fetch(
        "https://rebind.example/",
        &FetchInit::default(),
        &FetchOptions::default(),
    );
    assert_eq!(response.error, None);
    assert_eq!(response.status, Some(200));
    assert_eq!(response.body, "landed");
    assert_eq!(script.lookups("rebind.example"), 1);
}

#[test]
fn a_first_answer_in_the_metadata_range_is_still_refused() {
    let (_, resolver) =
        audit(Script::default().answering("metadata.example", &[&[METADATA], &[PUBLIC]]));
    for _ in 0..2 {
        let refusal = validate_target("https://metadata.example/", &*resolver).unwrap_err();
        assert_eq!(
            refusal,
            "blocked: metadata.example is a cloud metadata endpoint"
        );
    }
}

#[test]
fn a_redirect_to_a_name_of_another_class_is_still_refused() {
    let (_, resolver) = audit(
        Script::default()
            .answering("public.example", &[&[PUBLIC]])
            .answering("private.example", &[&[LOOPBACK], &[PUBLIC]]),
    );
    let target = validate_target("https://public.example/", &*resolver).unwrap();
    assert_eq!(target.class, Locality::Public);
    for _ in 0..2 {
        let refusal = validate_hop(
            "https://private.example/",
            &target.url,
            target.class,
            1,
            &*resolver,
        )
        .unwrap_err();
        assert_eq!(
            refusal,
            "blocked: redirect leaves the public target for a local host private.example (redirect hop 1)"
        );
    }
}

// `metadata` and `instance-data` are single labels, so the rules class them local
// by shape with no lookup. A cloud VM's search domain resolves them to the metadata
// endpoint, which only the connection gets to see.
#[test]
fn a_name_classed_by_shape_never_connects_to_a_metadata_address() {
    let (_, resolver) = audit(Script::default().answering("metadata", &[&[METADATA]]));
    assert_eq!(
        classify_host("metadata", &*resolver).unwrap(),
        Locality::Local
    );
    let error = transport(&resolver)
        .send(&local_get(
            "http://metadata/".to_string(),
            Duration::from_secs(2),
        ))
        .expect_err("refused before any connection");
    assert_eq!(
        error.to_string(),
        "NetworkError: metadata resolved to a cloud metadata address"
    );
}

// A name classed by its shape gets its first lookup at connect, so its answer has
// to be of the class its shape gave it, or nothing that answer holds is contacted.
#[test]
fn a_local_target_never_follows_a_shape_classed_name_to_an_answer_outside_its_class() {
    let off_class = std::net::TcpListener::bind((LOOPBACK, 0)).expect("bind loopback");
    off_class.set_nonblocking(true).unwrap();
    let mcp_port = off_class.local_addr().unwrap().port();
    let target = common::spawn_https(move |_| {
        RawResponse::new(
            302,
            &[("location", &format!("https://mcp:{mcp_port}/"))],
            b"",
        )
    });
    let (_, resolver) = audit(
        Script::default()
            .answering("localhost", &[&[LOOPBACK]])
            .answering("mcp", &[&[LOOPBACK, PUBLIC]]),
    );
    let ca = load_ca_file(std::path::Path::new(common::test_ca_path())).expect("the test CA");
    let transport =
        UreqTransport::with_resolver(UA, None, TrustConfig::new(ca), Arc::clone(&resolver));
    let fetch = FetchHandle::over_ureq(transport, UA);
    let url = format!("https://localhost:{}/", target.addr.port());
    let response = fetch.fetch(
        &url,
        &FetchInit::default(),
        &FetchOptions {
            timeout: Duration::from_secs(2),
            ..FetchOptions::default()
        },
    );
    assert_eq!(target.hits().len(), 1, "the target's own redirect was read");
    assert!(
        off_class.accept().is_err(),
        "an answer outside the name's class must never be contacted"
    );
    let error = response.error.expect("the hop is refused");
    assert!(
        error.starts_with("blocked: mcp is local by its name and resolved to a public address"),
        "{error}"
    );
}

#[test]
fn a_handler_refuses_a_nested_host_while_the_targets_class_is_unknown() {
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(MockTransport::new(
        Vec::new(),
        MockResponse::error("connection refused"),
    ));
    let mut ctx = common::handler_context::context(transport);
    assert_eq!(ctx.validate_nested("https://api.example.net/"), Ok(()));
    ctx.target_locality = None;
    let refusal = ctx.validate_nested("https://api.example.net/").unwrap_err();
    assert!(refusal.starts_with("blocked: "), "{refusal}");
    assert!(refusal.contains("unknown"), "{refusal}");
}

#[test]
fn a_public_run_refuses_a_nested_host_in_a_site_reserved_range_with_the_site_reason() {
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(MockTransport::new(
        Vec::new(),
        MockResponse::error("connection refused"),
    ));
    let mut ctx = common::handler_context::context(transport);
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
        let url = format!("https://{ip}/llms.txt");
        ctx.target_locality = Some(Locality::Public);
        assert_eq!(
            ctx.validate_nested(&url),
            Err(format!("blocked: ipv4 {ip} is in blocked range {range}"))
        );
        ctx.target_locality = Some(Locality::Local);
        assert_eq!(ctx.validate_nested(&url), Ok(()), "{ip}");
    }
}

#[test]
fn a_handle_over_a_transport_classifies_through_that_transports_resolver() {
    let origin = common::spawn(|_| RawResponse::new(200, &[], b"classified"));
    let (script, resolver) =
        audit(Script::default().answering("pinned.example", &[&[LOOPBACK], &[PUBLIC]]));
    let handle = FetchHandle::over_ureq(transport(&resolver), UA);
    assert_eq!(handle.classify("pinned.example").unwrap(), Locality::Local);
    // Plain HTTP on the fixture, so the handshake fails after the connection; the
    // connection is what asks the resolver.
    let url = format!("https://pinned.example:{}/", origin.addr.port());
    let response = handle.fetch(&url, &FetchInit::default(), &FetchOptions::default());
    assert!(response.status.is_none());
    assert!(
        response
            .error
            .as_deref()
            .is_some_and(|e| e.contains("TlsError") || e.contains("NetworkError")),
        "{response:?}"
    );
    assert_eq!(script.lookups("pinned.example"), 1);
}

#[test]
fn a_proxied_request_resolves_the_proxy_once_and_never_its_target() {
    let proxy = common::spawn_connect_proxy(|_| RawResponse::new(200, &[], b"via proxy"));
    let (script, resolver) = audit(Script::default().answering("proxy.example", &[&[LOOPBACK]]));
    // A forwarded request never resolves its target, so the tunnel is what lets
    // the lookup count below fail if the target were resolved here.
    let named = ureq::Proxy::builder(ureq::ProxyProtocol::Http)
        .host("proxy.example")
        .port(proxy.addr.port())
        .force_tunnel(true)
        .build()
        .expect("proxy url");
    let transport = UreqTransport::with_resolver(
        UA,
        Some(named),
        TrustConfig::default(),
        Arc::clone(&resolver),
    );
    for _ in 0..2 {
        let request = Request {
            via_proxy: true,
            ..plain_get("http://target.example/".to_string(), Duration::from_secs(5))
        };
        assert_eq!(transport.send(&request).expect("via the proxy").status, 200);
    }
    assert_eq!(script.lookups("proxy.example"), 1);
    assert_eq!(script.lookups("target.example"), 0);
}

/// A lookup that holds until the test lets it go, or until a request that
/// ignored its deadline would have failed the test's time check.
struct Held(Mutex<mpsc::Receiver<()>>);

impl Resolver for Held {
    fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        let _ = self.0.lock().unwrap().recv_timeout(Duration::from_secs(5));
        Err("released".to_string())
    }
}

#[test]
fn a_lookup_that_outlasts_the_request_ends_with_the_requests_deadline() {
    let (release, held) = mpsc::channel();
    let resolver = Arc::new(AuditResolver::new(Arc::new(Held(Mutex::new(held)))));
    let started = Instant::now();
    let error = transport(&resolver)
        .send(&plain_get(
            "http://slow.example/".to_string(),
            Duration::from_millis(200),
        ))
        .expect_err("no answer inside the deadline");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert!(
        matches!(
            error,
            TransportError::Timeout | TransportError::ConnectTimeout
        ),
        "{error:?}"
    );
    let _ = release.send(());
}

#[test]
fn a_lookup_failure_reads_as_the_resolvers_own_account_at_connect() {
    let (_, resolver) = audit(Script::default());
    let error = transport(&resolver)
        .send(&plain_get(
            "http://missing.example/".to_string(),
            Duration::from_secs(5),
        ))
        .expect_err("the name resolves to nothing");
    assert_eq!(
        error.to_string(),
        "NetworkError: no such host: missing.example"
    );
}

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read a source directory") {
        let path = entry.expect("read a directory entry").path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// Every host an audit decides about is classified through the audit's one
/// resolver. Code that builds a system resolver of its own classes a name by a
/// second lookup, which a shifting answer can make disagree with the audit's, so a
/// side request could read public a host the audit treats as local.
#[test]
fn only_the_audit_resolver_builds_a_system_resolver() {
    let allowed = [
        Path::new("src/web_audit/locality.rs"),
        Path::new("src/web_audit/audit_resolver.rs"),
    ];
    let mut sources = Vec::new();
    rust_files(Path::new("src"), &mut sources);
    let own: Vec<PathBuf> = sources
        .into_iter()
        .filter(|path| !allowed.contains(&path.as_path()))
        .filter(|path| {
            std::fs::read_to_string(path)
                .expect("read a source file")
                .contains("SystemResolver")
        })
        .collect();
    assert!(
        own.is_empty(),
        "{own:?} build a resolver of their own; take the audit's from the transport \
         (`UreqTransport::resolver`) so every classification is the audit's"
    );
}
