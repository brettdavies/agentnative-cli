//! Helpers shared by the integration tests.
//!
//! An in-test HTTP/1.1 responder that records every request it receives.

#![allow(dead_code)]

pub mod self_audit;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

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

fn write_response<W: Write>(mut stream: W, resp: &RawResponse) {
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
    out.push_str(&format!("content-length: {}\r\n", resp.body.len()));
    out.push_str("connection: close\r\n\r\n");
    let _ = stream.write_all(out.as_bytes());
    let _ = stream.write_all(&resp.body);
    let _ = stream.flush();
}
