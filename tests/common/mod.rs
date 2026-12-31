//! Helpers shared by the integration tests.
//!
//! In-test servers for the web-audit transport tests: a minimal HTTP/1.1
//! responder that records every request it receives, and a rustls server
//! that presents a fixed certificate chain.

#![allow(dead_code)]

#[cfg(feature = "web")]
pub mod corpus;
#[cfg(feature = "web")]
pub mod handler_context;
#[cfg(feature = "web")]
pub mod ledger;
#[cfg(feature = "web")]
pub mod panicking;
pub mod self_audit;
#[cfg(feature = "web")]
pub mod web_cli;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
#[cfg(feature = "web")]
use std::time::Duration;

/// An empty user-level config the tests own, so no audit reads the
/// developer's own `~/.anc.toml`. The file exists, so `anc` has no missing
/// `AGENTNATIVE_HOME_CONFIG` file to warn about on stderr.
pub fn empty_home_config() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty-home");
        std::fs::create_dir_all(&dir).expect("create the empty home directory");
        let file = dir.join(".anc.toml");
        std::fs::write(&file, "").expect("write the empty home config");
        file
    })
}

/// `bytes` as one gzip member.
pub fn gzip_of(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).expect("write to a vec");
    encoder.finish().expect("finish a vec")
}

/// One request as the server read it off the wire.
#[derive(Clone, Debug)]
pub struct RawRequest {
    pub method: String,
    /// The request target as sent: a path, or an absolute URL when the
    /// client speaks to the server as a proxy.
    pub target: String,
    /// Header names lowercased, in wire order.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RawRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// What the handler asks the server to write back.
#[derive(Clone, Debug)]
pub struct RawResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Send the body as one chunk rather than with a `content-length`.
    pub chunked: bool,
}

impl RawResponse {
    pub fn new(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Self {
        RawResponse {
            status,
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            body: body.to_vec(),
            chunked: false,
        }
    }

    /// This response with its body sent as one chunk.
    pub fn chunked(self) -> Self {
        RawResponse {
            chunked: true,
            ..self
        }
    }
}

pub struct Server {
    pub addr: SocketAddr,
    hits: Arc<Mutex<Vec<RawRequest>>>,
    scheme: &'static str,
}

impl Server {
    pub fn url(&self, path: &str) -> String {
        format!("{}://{}{}", self.scheme, self.addr, path)
    }

    pub fn hits(&self) -> Vec<RawRequest> {
        self.hits.lock().unwrap().clone()
    }
}

/// Spawn a plain HTTP server on a loopback port. Each connection carries one
/// request; the response closes it.
pub fn spawn<F>(handler: F) -> Server
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let hits: Arc<Mutex<Vec<RawRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&hits);
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let recorder = Arc::clone(&recorder);
            let handler = Arc::clone(&handler);
            thread::spawn(move || {
                if let Some(req) = read_request(&stream) {
                    recorder.lock().unwrap().push(req.clone());
                    let resp = handler(&req);
                    write_response(stream, &resp);
                }
            });
        }
    });
    Server {
        addr,
        hits,
        scheme: "http",
    }
}

fn read_request(stream: &TcpStream) -> Option<RawRequest> {
    read_request_from(stream.try_clone().ok()?)
}

fn read_request_from<R: Read>(stream: R) -> Option<RawRequest> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.trim_end().splitn(3, ' ');
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        let (name, value) = h.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let len: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    Some(RawRequest {
        method,
        target,
        headers,
        body,
    })
}

fn write_response<W: Write>(stream: W, resp: &RawResponse) {
    write_response_ending(stream, resp, "close");
}

fn write_response_ending<W: Write>(mut stream: W, resp: &RawResponse, connection: &str) {
    let reason = match resp.status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        404 => "Not Found",
        _ => "Status",
    };
    let mut out = format!("HTTP/1.1 {} {}\r\n", resp.status, reason);
    for (n, v) in &resp.headers {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    if resp.chunked {
        out.push_str("transfer-encoding: chunked\r\n");
    } else {
        out.push_str(&format!("content-length: {}\r\n", resp.body.len()));
    }
    out.push_str(&format!("connection: {connection}\r\n\r\n"));
    let _ = stream.write_all(out.as_bytes());
    if resp.chunked {
        if !resp.body.is_empty() {
            let _ = write!(stream, "{:x}\r\n", resp.body.len());
            let _ = stream.write_all(&resp.body);
            let _ = stream.write_all(b"\r\n");
        }
        let _ = stream.write_all(b"0\r\n\r\n");
    } else {
        let _ = stream.write_all(&resp.body);
    }
    let _ = stream.flush();
}

/// Spawn an HTTP CONNECT proxy on a loopback port. The CONNECT request is
/// recorded with its `host:port` target and answered with 200; the request
/// tunneled after it is recorded with its path and answered by the handler.
/// This is the wire shape ureq's HTTP proxy speaks for an `https://` target,
/// and for any target when the proxy forces the tunnel. A request that is not
/// a CONNECT, such as an `http://` target forwarded in absolute-form, is
/// recorded and answered by the handler.
pub fn spawn_connect_proxy<F>(handler: F) -> Server
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let hits: Arc<Mutex<Vec<RawRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&hits);
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let recorder = Arc::clone(&recorder);
            let handler = Arc::clone(&handler);
            thread::spawn(move || {
                let Some(connect) = read_request(&stream) else {
                    return;
                };
                recorder.lock().unwrap().push(connect.clone());
                if connect.method != "CONNECT" {
                    write_response(stream, &handler(&connect));
                    return;
                }
                let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                let _ = stream.flush();
                if let Some(inner) = read_request(&stream) {
                    recorder.lock().unwrap().push(inner.clone());
                    write_response(stream, &handler(&inner));
                }
            });
        }
    });
    Server {
        addr,
        hits,
        scheme: "http",
    }
}

/// Spawn a server that accepts connections and never answers them.
pub fn spawn_silent() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            held.push(stream);
        }
    });
    addr
}

/// Spawn a server that drops its first `closes` connections without
/// writing a byte, then answers every later one with `body`. A server that
/// closes an idle keep-alive connection, or one that answers HTTP/1.0 and
/// closes every connection, looks exactly like this to a client holding a
/// pooled socket. The returned counter carries how many connections were
/// accepted in total.
pub fn spawn_closing(closes: usize, body: &'static str) -> (SocketAddr, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let accepted: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&accepted);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let seen = {
                let mut n = counter.lock().unwrap();
                *n += 1;
                *n
            };
            if seen <= closes {
                // Close without reading or writing: the client's request
                // never reaches an HTTP responder.
                drop(stream);
                continue;
            }
            if read_request(&stream).is_some() {
                write_response(
                    stream,
                    &RawResponse::new(200, &[("content-type", "text/plain")], body.as_bytes()),
                );
            }
        }
    });
    (addr, accepted)
}

/// A rustls server config presenting the given PEM certificate chain and
/// key.
#[cfg(feature = "web")]
fn tls_server_config(cert_pem: &[u8], key_pem: &[u8]) -> Arc<rustls::ServerConfig> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<_, _>>()
        .expect("certificate pem");
    let key = PrivateKeyDer::from_pem_slice(key_pem).expect("key pem");
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .expect("server config");
    Arc::new(config)
}

#[cfg(feature = "web")]
/// A TLS server that answers one request per connection with `head` and then
/// holds the connection open for `hold`, with no body bytes.
pub fn spawn_https_holding_body(head: &'static str, hold: Duration) -> SocketAddr {
    let config = tls_server_config(CA_SIGNED_CERT_PEM, CA_SIGNED_KEY_PEM);
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let config = Arc::clone(&config);
            thread::spawn(move || {
                let Ok(mut conn) = rustls::ServerConnection::new(config) else {
                    return;
                };
                let mut tls = rustls::Stream::new(&mut conn, &mut stream);
                let mut request = [0u8; 4096];
                if tls.read(&mut request).is_err() {
                    return;
                }
                let _ = tls.write_all(head.as_bytes());
                let _ = tls.flush();
                thread::sleep(hold);
            });
        }
    });
    addr
}

/// Spawn a TLS server presenting the given PEM certificate and key. It
/// completes the handshake when the client accepts the chain and otherwise
/// returns after the client's alert; it never serves HTTP.
#[cfg(feature = "web")]
pub fn spawn_tls(cert_pem: &[u8], key_pem: &[u8]) -> SocketAddr {
    let config = tls_server_config(cert_pem, key_pem);
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let config = Arc::clone(&config);
            thread::spawn(move || {
                let mut conn = rustls::ServerConnection::new(config).expect("server connection");
                while conn.is_handshaking() {
                    if conn.complete_io(&mut stream).is_err() {
                        break;
                    }
                }
                conn.send_close_notify();
                let _ = conn.complete_io(&mut stream);
            });
        }
    });
    addr
}

/// The test CA, and a leaf it signed for `localhost` and `127.0.0.1`, from
/// `tests/fixtures/tls/`.
#[cfg(feature = "web")]
pub const TEST_CA_PEM: &[u8] = include_bytes!("../fixtures/tls/ca.cert.pem");
#[cfg(feature = "web")]
pub const CA_SIGNED_CERT_PEM: &[u8] = include_bytes!("../fixtures/tls/ca-signed.cert.pem");
#[cfg(feature = "web")]
pub const CA_SIGNED_KEY_PEM: &[u8] = include_bytes!("../fixtures/tls/ca-signed.key.pem");

/// The test CA's path, for a `--ca-cert` argument.
#[cfg(feature = "web")]
pub fn test_ca_path() -> &'static str {
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/tls/ca.cert.pem"
    )
}

/// Spawn an HTTPS server on a loopback port, presenting the leaf the test
/// CA signed. Each connection carries one request; the response closes it.
/// A connection whose handshake fails records nothing.
#[cfg(feature = "web")]
pub fn spawn_https<F>(handler: F) -> Server
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    https_server(handler, Connections::CloseAfterOne).server
}

/// An HTTPS server that holds its connections open between requests, and how
/// many connections it has accepted.
#[cfg(feature = "web")]
pub struct KeepAliveServer {
    pub server: Server,
    accepted: Arc<Mutex<usize>>,
}

#[cfg(feature = "web")]
impl KeepAliveServer {
    /// Connections accepted so far.
    pub fn accepted(&self) -> usize {
        *self.accepted.lock().unwrap()
    }
}

/// Spawn an HTTPS server on a loopback port that answers every request on a
/// connection, presenting the leaf the test CA signed. It is the server a
/// connection pool can save a handshake against.
#[cfg(feature = "web")]
pub fn spawn_https_keep_alive<F>(handler: F) -> KeepAliveServer
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    https_server(handler, Connections::KeepAlive)
}

/// [`spawn_https_keep_alive`], where a connection answers one request and dies
/// when a later request on it matches `dies`: it reads that request and closes
/// without answering, which a client holding it idle cannot see coming.
#[cfg(feature = "web")]
pub fn spawn_https_dying_on_reuse<F>(handler: F, dies: fn(&RawRequest) -> bool) -> KeepAliveServer
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    https_server(handler, Connections::DieOnReuse(dies))
}

#[cfg(feature = "web")]
#[derive(Clone, Copy)]
enum Connections {
    CloseAfterOne,
    KeepAlive,
    DieOnReuse(fn(&RawRequest) -> bool),
}

#[cfg(feature = "web")]
fn https_server<F>(handler: F, connections: Connections) -> KeepAliveServer
where
    F: Fn(&RawRequest) -> RawResponse + Send + Sync + 'static,
{
    let config = tls_server_config(CA_SIGNED_CERT_PEM, CA_SIGNED_KEY_PEM);
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let hits: Arc<Mutex<Vec<RawRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let accepted: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let (recorder, counter) = (Arc::clone(&hits), Arc::clone(&accepted));
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            *counter.lock().unwrap() += 1;
            let recorder = Arc::clone(&recorder);
            let handler = Arc::clone(&handler);
            let config = Arc::clone(&config);
            thread::spawn(move || {
                let conn = rustls::ServerConnection::new(config).expect("server connection");
                let mut tls = rustls::StreamOwned::new(conn, stream);
                let mut answered = false;
                while let Some(req) = read_request_from(&mut tls) {
                    if let Connections::DieOnReuse(dies) = connections
                        && answered
                        && dies(&req)
                    {
                        break;
                    }
                    recorder.lock().unwrap().push(req.clone());
                    let resp = handler(&req);
                    let closes = matches!(connections, Connections::CloseAfterOne);
                    let header = if closes { "close" } else { "keep-alive" };
                    write_response_ending(&mut tls, &resp, header);
                    answered = true;
                    if closes {
                        tls.conn.send_close_notify();
                        let _ = tls.flush();
                        break;
                    }
                }
            });
        }
    });
    KeepAliveServer {
        server: Server {
            addr,
            hits,
            scheme: "https",
        },
        accepted,
    }
}
