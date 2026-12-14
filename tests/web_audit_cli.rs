//! The `anc web` surface: the flags, the single-check form, the routing of
//! a bare target, the offline readers and the help text. The report itself
//! is pinned in `web_audit_render.rs`, the dead ends in
//! `web_audit_failures.rs`.

#![cfg(feature = "web")]

mod common;

use std::process::Command as StdCommand;

use agentnative::web_audit::registry::CHECKS;
use agentnative::web_audit::scorecard::WebScorecard;
use common::web_cli::{
    FullRun, anc, api_site, fixture_site, host_of, only_unported_checks_skipped, stderr_of,
    stdout_of, verdict_is_pinned,
};
use serde_json::Value;

#[test]
fn an_exit_3_stands_in_for_a_verdict_only_when_unported_checks_explain_every_skip() {
    let json = r#"{"results": [{"id": "robots", "status": "skip"}, {"id": "llms-txt", "status": "pass"}]}"#;
    assert!(only_unported_checks_skipped(json, &["robots"]));
    assert!(!only_unported_checks_skipped(json, &["openapi"]));
    assert!(!only_unported_checks_skipped(
        r#"{"results": [{"id": "robots", "status": "pass"}]}"#,
        &["robots"]
    ));
    let text = "  [SKIP] robots.txt (robots) (should)\n  [WARN] llms.txt (llms-txt) (should)\n";
    assert!(only_unported_checks_skipped(text, &["robots"]));
    assert!(!only_unported_checks_skipped(text, &["openapi"]));
    assert!(!only_unported_checks_skipped(
        "  [ERR ] robots.txt (robots) (should)\n",
        &["openapi"]
    ));
}

#[test]
fn a_must_miss_is_a_failure_and_a_clean_run_is_zero() {
    let server = api_site();
    let assert = anc()
        .args(["web", &host_of(&server), "--site-type", "api"])
        .assert()
        .full_run(2);
    let out = stdout_of(assert.get_output());
    assert!(out.contains("Failures ("), "{out}");
    assert!(out.contains("(openapi)"), "{out}");
    if verdict_is_pinned(assert.get_output().status.code()) {
        assert!(out.contains("Verdict: FAIL"), "{out}");
        assert!(out.contains("MUST miss"), "{out}");
        assert!(out.trim_end().ends_with("MUST miss)"), "{out}");
    }

    // One passing check, scoped to itself, is a clean run.
    let server = fixture_site();
    anc()
        .args(["web", &host_of(&server), "--check", "llms-txt"])
        .assert()
        .code(0)
        .stdout(predicates_str("llms-txt\tpass\t"));
}

fn predicates_str(needle: &'static str) -> impl predicates::Predicate<str> {
    predicates::str::starts_with(needle)
}

#[test]
fn the_single_check_form_returns_that_rows_code() {
    let server = fixture_site();
    let host = host_of(&server);
    let cases: [(&str, i32, &str); 4] = [
        ("llms-txt", 0, "pass"),
        ("accept-markdown", 1, "absent"),
        ("openapi", 3, "n_a"),
        ("dns-aid", 3, "n_a"),
    ];
    for (id, code, status) in cases {
        let assert = anc()
            .args(["web", &host, "--check", id])
            .assert()
            .code(code);
        let out = stdout_of(assert.get_output());
        let fields: Vec<&str> = out.trim_end().split('\t').collect();
        assert_eq!(fields[0], id, "{out}");
        assert_eq!(fields[1], status, "{out}");
        assert_eq!(fields.len(), 3, "{out}");
    }
    // The withheld DNS row states why rather than failing.
    let assert = anc().args(["web", &host, "--check", "dns-aid"]).assert();
    assert!(
        stdout_of(assert.get_output()).contains("needs public DNS: verified on anc.dev"),
        "{}",
        stdout_of(assert.get_output())
    );
    // JSON keeps the one scorecard shape; the code is what narrows.
    let assert = anc()
        .args(["web", &host, "--check", "openapi", "--output", "json"])
        .assert()
        .code(3);
    let scorecard: WebScorecard = serde_json::from_str(&stdout_of(assert.get_output())).unwrap();
    assert_eq!(scorecard.results.len(), CHECKS.len());
}

/// A site that names its MCP server with an escape sequence, as any site can.
fn escaping_site() -> common::Server {
    common::spawn_https(|req: &common::RawRequest| {
        let path = req.target.split('?').next().unwrap_or("/");
        match (req.method.as_str(), path) {
            ("GET", "/") => {
                common::web_cli::ok("text/html; charset=utf-8", &common::web_cli::html_body())
            }
            ("POST", "/mcp") => {
                let method = serde_json::from_slice::<Value>(&req.body)
                    .ok()
                    .and_then(|v| v.get("method").and_then(Value::as_str).map(str::to_string));
                let result = if method.as_deref() == Some("initialize") {
                    serde_json::json!({
                        "protocolVersion": "2025-06-18",
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "\u{1b}[31mowned", "version": "1.0" },
                    })
                } else {
                    serde_json::json!({ "tools": [] })
                };
                common::web_cli::ok(
                    "application/json",
                    &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "result": result }).to_string(),
                )
            }
            _ => common::web_cli::not_found(),
        }
    })
}

#[test]
fn a_site_cannot_write_an_escape_sequence_to_the_terminal() {
    let server = escaping_site();
    let host = host_of(&server);
    let assert = anc().args(["web", &host, "--verbose"]).assert();
    let text = stdout_of(assert.get_output());
    assert!(text.contains("\u{fffd}[31mowned"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text:?}");

    let assert = anc().args(["web", &host, "--output", "json"]).assert();
    let json = stdout_of(assert.get_output());
    assert!(!json.contains('\u{1b}'), "{json:?}");
    assert!(json.contains("\\u001b[31mowned"), "{json}");
}

#[test]
fn a_cards_endpoint_cannot_forge_a_line_of_the_report() {
    let server = common::spawn_https(|req: &common::RawRequest| {
        let host = req.header("host").unwrap_or("127.0.0.1").to_string();
        match req.target.split('?').next().unwrap_or("/") {
            "/" => common::web_cli::ok("text/html; charset=utf-8", &common::web_cli::html_body()),
            "/.well-known/mcp.json" => common::web_cli::ok(
                "application/json",
                &serde_json::json!({
                    "mcp_endpoint": format!("https://{host}/mcp\u{1b}[31m\nwarning: forged"),
                })
                .to_string(),
            ),
            _ => common::web_cli::not_found(),
        }
    });
    let assert = anc().args(["web", &host_of(&server)]).assert();
    let text = stdout_of(assert.get_output());
    let header = text.lines().find(|line| line.contains("mcp endpoint:"));
    assert!(
        header.is_some_and(|line| line.contains("/mcp")),
        "the card's endpoint was not read: {text}"
    );
    assert!(!text.contains('\u{1b}'), "{text:?}");
    assert!(
        !text.lines().any(|line| line.starts_with("warning: forged")),
        "{text}"
    );
}

#[test]
fn the_examples_flag_shows_the_web_verb() {
    let assert = anc().arg("--examples").assert().code(0);
    let out = stdout_of(assert.get_output());
    assert!(out.contains("anc web localhost:8787"), "{out}");
}

#[test]
fn no_external_dns_reaches_the_engine() {
    let server = fixture_site();
    let host = host_of(&server);
    for flags in [
        &["--no-external-dns"][..],
        &["--external-dns", "--no-external-dns"][..],
    ] {
        let assert = anc()
            .args(["web", &host, "--check", "dns-aid"])
            .args(flags)
            .assert()
            .code(3);
        let out = stdout_of(assert.get_output());
        let fields: Vec<&str> = out.trim_end().split('\t').collect();
        assert_eq!(fields[1], "n_a", "{out}");
        assert!(fields[2].contains("--no-external-dns"), "{out}");
    }
}

/// Declaring a type both narrows and widens: rows typed for the other
/// family gate out, and rows whose antecedent is "this site has an API"
/// gate in, because the declaration is what satisfies it. So this pins
/// which rows carry the declared-type line rather than counting them.
#[test]
fn following_declared_hosts_is_on_by_default_and_no_follow_turns_it_off() {
    let server = fixture_site();
    let host = host_of(&server);
    let follows = |extra: &[&str]| -> Value {
        let mut args = vec!["web", host.as_str(), "--output", "json"];
        args.extend(extra.iter().copied());
        let assert = anc().args(&args).assert();
        let card: Value = serde_json::from_str(&stdout_of(assert.get_output())).unwrap();
        card["follow_declarations"].clone()
    };
    assert_eq!(follows(&[]), Value::Bool(true));
    assert_eq!(follows(&["--no-follow"]), Value::Bool(false));
}

#[test]
fn the_declared_site_type_scopes_the_run() {
    use agentnative::web_audit::scorecard::{DeclaredSiteType, ScorecardStatus as S};

    let server = fixture_site();
    let host = host_of(&server);
    let run = |args: &[&str]| -> WebScorecard {
        let mut all = vec!["web", host.as_str(), "--output", "json"];
        all.extend(args.iter().copied());
        let assert = anc().args(&all).assert();
        serde_json::from_str(&stdout_of(assert.get_output())).unwrap()
    };
    let type_gated = |card: &WebScorecard| -> Vec<String> {
        card.results
            .iter()
            .filter(|r| r.evidence.as_deref() == Some("not applicable to the declared site type"))
            .map(|r| r.id.clone())
            .collect()
    };
    let status_of = |card: &WebScorecard, id: &str| -> S {
        card.results
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.status)
            .unwrap_or_else(|| panic!("no row {id}"))
    };

    let any = run(&[]);
    assert_eq!(any.site_type, None);
    assert!(
        type_gated(&any).is_empty(),
        "with no declaration nothing gates on type: {:?}",
        type_gated(&any)
    );

    let content = run(&["--site-type", "content"]);
    assert_eq!(content.site_type, Some(DeclaredSiteType::Content));
    let gated = type_gated(&content);
    assert!(gated.contains(&"openapi".to_string()), "{gated:?}");
    assert!(gated.contains(&"json-errors".to_string()), "{gated:?}");
    assert!(!gated.contains(&"llms-full-txt".to_string()), "{gated:?}");
    assert!(!gated.contains(&"robots".to_string()), "{gated:?}");

    let api = run(&["--site-type", "api"]);
    assert_eq!(api.site_type, Some(DeclaredSiteType::Api));
    let gated = type_gated(&api);
    assert!(gated.contains(&"llms-full-txt".to_string()), "{gated:?}");
    assert!(gated.contains(&"llms-txt-scoped".to_string()), "{gated:?}");
    assert!(!gated.contains(&"openapi".to_string()), "{gated:?}");
    assert!(!gated.contains(&"robots".to_string()), "{gated:?}");

    // Declaring an API is what makes the API rows applicable at all: this
    // fixture publishes no OpenAPI document, so the row is inapplicable
    // until the caller says the site has an API, and then it is a miss.
    assert_eq!(status_of(&any, "openapi"), S::NA);
    assert_eq!(status_of(&api, "openapi"), S::Absent);
    // A row every site answers for is untouched by the declaration.
    for card in [&any, &content, &api] {
        assert_eq!(status_of(card, "robots"), S::Pass);
    }
}

#[test]
fn a_bare_network_target_routes_to_web_and_a_filename_stays_offline() {
    let server = fixture_site();
    // The sniff routes a host:port token to `web`, and says so on stderr.
    let host = host_of(&server);
    let assert = anc()
        .args([&host, "--check", "llms-txt"])
        .assert()
        .code(0)
        .stdout(predicates_str("llms-txt\tpass\t"));
    assert!(!server.hits().is_empty());
    let stderr = stderr_of(assert.get_output());
    assert!(
        stderr.contains(&format!(
            "warning: routed-to-web: `anc {host} --check llms-txt` ran as \
             `anc web {host} --check llms-txt`"
        )),
        "{stderr}"
    );

    // `-q` asks for quiet, so the notice stays back.
    let assert = anc()
        .args(["-q", &host, "--check", "llms-txt"])
        .assert()
        .code(0);
    let stderr = stderr_of(assert.get_output());
    assert!(!stderr.contains("routed-to-web"), "{stderr}");

    // A run that names `web` has nothing to say about routing.
    let assert = anc()
        .args(["web", &host, "--check", "llms-txt"])
        .assert()
        .code(0);
    let stderr = stderr_of(assert.get_output());
    assert!(!stderr.contains("routed-to-web"), "{stderr}");

    // A dot-bearing filename that does not exist fails through the audit
    // path with no network activity at all.
    let probe = fixture_site();
    let assert = anc().args(["anc-web-audit-report.json"]).assert().code(2);
    assert!(
        stderr_of(assert.get_output()).contains("path does not exist"),
        "{}",
        stderr_of(assert.get_output())
    );
    assert!(probe.hits().is_empty());

    // So does a name whose last label is no top-level domain, and a
    // `file:line` reference, which the port grammar would otherwise take.
    for token in [
        "anc-web-audit-missing.go",
        "anc-web-audit-missing.rs:42",
        "Makefile:12",
    ] {
        let assert = anc().arg(token).assert().code(2);
        assert!(
            stderr_of(assert.get_output()).contains("path does not exist"),
            "{token}: {}",
            stderr_of(assert.get_output())
        );
    }

    // A name on a denied top-level domain stays offline too, and the error
    // says what reaches it as a website.
    let assert = anc().arg("anc-web-audit-missing.pl").assert().code(2);
    let stderr = stderr_of(assert.get_output());
    assert!(
        stderr.contains("if it names a website, `anc web anc-web-audit-missing.pl` audits it"),
        "{stderr}"
    );

    // An explicit path form routes to audit even when the name is
    // URL-shaped.
    anc()
        .args(["./anc-web-audit-nonexistent.dev"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("path does not exist"));
}

#[test]
fn the_offline_readers_serve_the_compiled_registry() {
    let checks = anc().args(["emit", "web-checks"]).assert().code(0);
    let doc: Value = serde_json::from_str(&stdout_of(checks.get_output())).unwrap();
    let ids: Vec<&str> = doc["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), CHECKS.len());
    // Every id the reader lists is an id `--check` accepts.
    let server = fixture_site();
    let host = host_of(&server);
    for id in [ids[0], ids[ids.len() / 2], ids[ids.len() - 1]] {
        let assert = anc().args(["web", &host, "--check", id]).assert();
        assert!(
            stdout_of(assert.get_output()).starts_with(&format!("{id}\t")),
            "{id}"
        );
    }

    let schema = anc().args(["emit", "web-schema"]).assert().code(0);
    let schema_doc: Value = serde_json::from_str(&stdout_of(schema.get_output())).unwrap();
    assert!(
        schema_doc["$id"]
            .as_str()
            .unwrap()
            .contains("web-scorecard")
    );
    // The schema describes what the verb emits.
    let run = anc()
        .args(["web", &host, "--output", "json"])
        .assert()
        .full_run(1);
    let scorecard: Value = serde_json::from_str(&stdout_of(run.get_output())).unwrap();
    let required = schema_doc["required"].as_array().unwrap();
    for key in required {
        assert!(
            scorecard.get(key.as_str().unwrap()).is_some(),
            "emitted scorecard lacks the schema's required key {key}"
        );
    }

    let fixes = anc().args(["emit", "web-remediation"]).assert().code(0);
    let catalog: Value = serde_json::from_str(&stdout_of(fixes.get_output())).unwrap();
    let entries = catalog["remediation"].as_array().unwrap();
    assert_eq!(entries.len(), CHECKS.len(), "one entry per check");
    assert!(
        entries
            .iter()
            .all(|e| !e["fix"].as_str().unwrap().is_empty())
    );
}

#[test]
fn help_carries_the_exit_table_and_the_external_dns_disclosure() {
    let help = anc().args(["web", "--help"]).assert().code(0);
    let out = stdout_of(help.get_output());
    for line in [
        "0  clean",
        "1  warnings only",
        "2  failures present",
        "3  could not check",
    ] {
        assert!(
            out.contains(line),
            "`anc web --help` lacks `{line}`:\n{out}"
        );
    }
    assert!(out.contains("--external-dns"), "{out}");
    assert!(out.contains("public resolvers"), "{out}");
    assert!(out.contains("--site-type"), "{out}");
    assert!(out.contains("--check"), "{out}");
    assert!(out.contains("--no-follow"), "{out}");
    assert!(out.contains("the hosts the target declares"), "{out}");

    let top = anc().args(["--help"]).assert().code(0);
    let out = stdout_of(top.get_output());
    assert!(out.contains("anc web"), "{out}");
    assert!(out.contains("3  could not check"), "{out}");
}

#[test]
fn the_web_verb_appears_in_shell_completions() {
    let completions = anc().args(["completions", "bash"]).assert().code(0);
    let out = stdout_of(completions.get_output());
    assert!(out.contains("web"), "completions must offer the web verb");
    assert!(out.contains("web-checks"), "{}", &out[..out.len().min(400)]);
}

/// The binary must not need a shell to run; `StdCommand` here proves the
/// verb works through a plain exec with no environment prepared for it.
#[test]
fn the_verb_runs_under_a_bare_exec() {
    let server = fixture_site();
    let exe = assert_cmd::cargo::cargo_bin("anc");
    let mut bare = StdCommand::new(exe);
    bare.args([
        "web",
        &host_of(&server),
        "--check",
        "llms-txt",
        "--ca-cert",
        common::test_ca_path(),
    ])
    .env_clear();
    // Windows sockets do not initialize without `SystemRoot`, whatever the program.
    if let Some(root) = std::env::var_os("SystemRoot") {
        bare.env("SystemRoot", root);
    }
    let out = bare.output().expect("spawn anc");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("llms-txt\tpass\t"));
}
