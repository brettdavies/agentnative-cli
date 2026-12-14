//! Shared scaffolding for the `anc web` test binaries: the command under
//! test, and the fixture sites it audits.

use std::io::Write as _;
use std::process::Output;

use agentnative::web_audit::registry::CHECKS;
use assert_cmd::Command;
use assert_cmd::assert::Assert;

use super::{RawRequest, RawResponse, Server};

/// The checks this build cannot run, each bound to a handler kind or eval rule
/// the engine has not ported.
pub fn unported_checks() -> Vec<&'static str> {
    CHECKS
        .iter()
        .filter(|c| !c.is_ported())
        .map(|c| c.id)
        .collect()
}

/// A test gives up only its verdict, and says so past libtest's capture:
/// `scripts/web-audit-bump.sh` lists these lines in the bump PR, so a stand-down
/// cannot pass unseen.
fn stand_down(what: &str, why: &str) {
    let test = std::thread::current();
    let line = format!(
        "standing down: {}: {what}, because {why}\n",
        test.name().unwrap_or("a test"),
    );
    // One write: libtest shares this log, and a line split by its output would be lost.
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// A check this build cannot run skips wherever it applies, which makes that full
/// run "could not check" whatever else it found. Where the site's type or an
/// antecedent rules the check out, its row is N/A and the run keeps its verdict. The
/// ledger holds the gap and the release gate refuses a release with it.
fn stand_down_for_unported(what: &str) {
    stand_down(
        what,
        &format!(
            "of checks bound Unsupported: {}",
            unported_checks().join(", ")
        ),
    );
}

/// Whether the run has a row that kept it from a verdict, and every such row belongs
/// to one of `unported`: a JSON scorecard's `skip` and `error` results, or the text
/// rows marked SKIP or ERR.
pub fn only_unported_checks_skipped(stdout: &str, unported: &[&str]) -> bool {
    let rows: Vec<String> = match serde_json::from_str::<serde_json::Value>(stdout) {
        Ok(doc) => doc["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| matches!(r["status"].as_str(), Some("skip" | "error")))
            .map(|r| format!("({})", r["id"].as_str().unwrap_or_default()))
            .collect(),
        Err(_) => stdout
            .lines()
            .filter(|l| l.contains("[SKIP]") || l.contains("[ERR ]"))
            .map(str::to_string)
            .collect(),
    };
    !rows.is_empty()
        && rows
            .iter()
            .all(|row| unported.iter().any(|id| row.contains(&format!("({id})"))))
}

/// An exit 3 stands in for a verdict only while a check is unported, and only when
/// unported checks are all that kept the run from one.
fn exit_3_is_unported(output: &Output) -> bool {
    let unported = unported_checks();
    if output.status.code() != Some(3) || unported.is_empty() {
        return false;
    }
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(
        only_unported_checks_skipped(&out, &unported),
        "exit 3 with a row no unported check explains:\n{out}"
    );
    true
}

/// A full run's exit code: `code`, or 3 when [`exit_3_is_unported`].
pub trait FullRun {
    fn full_run(self, code: i32) -> Self;
}

impl FullRun for Assert {
    fn full_run(self, code: i32) -> Self {
        if exit_3_is_unported(self.get_output()) {
            stand_down_for_unported(&format!("the run exited 3, not {code}"));
            return self;
        }
        self.code(code)
    }
}

/// Whether a full run's exit code is a verdict on the site, or an exit 3 that
/// [`exit_3_is_unported`].
pub fn ended_in_a_verdict(output: &Output) -> bool {
    if exit_3_is_unported(output) {
        stand_down_for_unported("the run exited 3, not a verdict");
        return true;
    }
    matches!(output.status.code(), Some(0..=2))
}

/// Whether a full run's verdict and closing lines say what the rows earned: they do
/// unless it exited 3 while a check is unported.
pub fn verdict_is_pinned(code: Option<i32>) -> bool {
    if code != Some(3) || unported_checks().is_empty() {
        return true;
    }
    stand_down_for_unported("the verdict and closing lines read could not check");
    false
}

/// Whether a run over a corpus scenario earns its verdict: every check runs, and the
/// scenario itself reproduces.
pub fn scenario_verdict_is_pinned(scenario: &str, ledgered: bool) -> bool {
    if ledgered {
        stand_down(
            "the score is not pinned",
            &format!("{scenario} has ledger entries"),
        );
        return false;
    }
    if !unported_checks().is_empty() {
        stand_down_for_unported("the score is not pinned");
        return false;
    }
    true
}

/// The binary, with the test CA standing in for the OS trust store:
/// rustls-native-certs reads `SSL_CERT_FILE` in place of the platform
/// store, and every fixture site is a local target, which trusts that
/// store. A test that needs the machine's own store removes the variable.
pub fn anc() -> Command {
    let mut cmd = Command::cargo_bin("anc").expect("binary should exist");
    cmd.env("SSL_CERT_FILE", super::test_ca_path())
        .env_remove("SSL_CERT_DIR")
        .env_remove("ANC_WEB_TOKEN")
        .env_remove("ANC_WEB_TOKEN_HOST");
    cmd
}

pub const HTML_HEAD: &str = "<!doctype html><html><head>\
<meta name=\"description\" content=\"A fixture site for the web-audit CLI tests.\">\
<link rel=\"alternate\" type=\"text/markdown\" href=\"/index.md\">\
</head><body><main><h1>Fixture</h1><p>";
pub const HTML_TAIL: &str =
    "</p></main><noscript><a href=\"/llms.txt\">llms.txt</a></noscript></body></html>";

pub fn html_body() -> String {
    let prose = "Readable prose about the fixture service and its agent surfaces. ".repeat(6);
    format!("{HTML_HEAD}{prose}{HTML_TAIL}")
}

pub fn ok(content_type: &str, body: &str) -> RawResponse {
    RawResponse::new(200, &[("content-type", content_type)], body.as_bytes())
}

pub fn not_found() -> RawResponse {
    RawResponse::new(
        404,
        &[("content-type", "text/html; charset=utf-8")],
        b"<html><body><h1>Not found</h1></body></html>",
    )
}

/// A site that publishes llms.txt and robots.txt and serves HTML at the
/// root: every MUST applicable to it passes, and a handful of SHOULDs miss.
/// It serves HTTPS with a leaf the test CA signed, which [`anc`] trusts.
pub fn fixture_site() -> Server {
    super::spawn_https(fixture_page)
}

/// [`fixture_site`] over plain HTTP, for proving no plaintext request
/// reaches it.
pub fn plaintext_site() -> Server {
    super::spawn(fixture_page)
}

fn fixture_page(req: &RawRequest) -> RawResponse {
    let path = req.target.split('?').next().unwrap_or("/");
    match path {
        "/" => ok("text/html; charset=utf-8", &html_body()),
        "/llms.txt" => ok(
            "text/plain; charset=utf-8",
            "# Fixture\n\n> A fixture site for the audit.\n\n## When to use\n\n- [Home](/)\n",
        ),
        "/robots.txt" => ok("text/plain", "User-agent: *\nAllow: /\n"),
        _ => not_found(),
    }
}

/// A site whose root is a MUST-bearing API surface that answers wrongly,
/// so the run has a real failure to report.
pub fn api_site() -> Server {
    super::spawn_https(|req: &RawRequest| {
        let path = req.target.split('?').next().unwrap_or("/");
        match path {
            "/" => ok("text/html; charset=utf-8", &html_body()),
            // A declared API with no OpenAPI document: openapi is a MUST.
            "/llms.txt" => ok(
                "text/plain; charset=utf-8",
                "# API fixture\n\n> An API.\n\n- [API](/api/v1/things)\n",
            ),
            _ => not_found(),
        }
    })
}

pub fn host_of(server: &Server) -> String {
    server.addr.to_string()
}

pub fn stdout_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
