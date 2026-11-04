//! Every `anc web` path that ends without a scorecard: what the run says
//! went wrong, what it says caused it, and what it tells the caller to do
//! next, in text and in the structured envelope.

#![cfg(feature = "web")]

mod common;

use agentnative::web_audit::registry::RETIRED_CHECKS;
use common::web_cli::{anc, fixture_site, host_of, plaintext_site, stderr_of, stdout_of};
use serde_json::Value;

#[test]
fn an_unreachable_target_names_the_problem_the_cause_and_the_next_command() {
    // A port nothing listens on: the connection is refused at once.
    let dead = "127.0.0.1:9";
    let assert = anc().args(["web", dead]).assert().code(3);
    let err = stderr_of(assert.get_output());
    assert!(
        stdout_of(assert.get_output()).is_empty(),
        "stdout must stay empty"
    );
    assert!(err.contains("did not answer any probe"), "{err}");
    assert!(
        err.contains("no HTTP response from https://127.0.0.1:9/"),
        "{err}"
    );
    assert!(err.contains("check that the server is running"), "{err}");
    assert!(err.contains("next: anc web 127.0.0.1:9 --verbose"), "{err}");
    assert!(err.trim_end().ends_with("exit 3: could not check"), "{err}");

    let assert = anc()
        .args(["web", dead, "--output", "json"])
        .assert()
        .code(3);
    assert!(
        stdout_of(assert.get_output()).is_empty(),
        "stdout must stay empty"
    );
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(envelope["kind"], Value::from("runtime"));
    assert_eq!(envelope["error"], Value::from("target-unreachable"));
    assert_eq!(envelope["exit_code"], Value::from(3));
    assert_eq!(envelope["next_step"]["action"], Value::from("retry"));
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from("anc web 127.0.0.1:9 --output json --verbose")
    );
    assert!(envelope["next_step"]["docs"].as_str().is_some());
    assert!(
        envelope["message"]
            .as_str()
            .unwrap()
            .contains("127.0.0.1:9")
    );
}

#[test]
fn a_scheme_less_dot_bearing_target_says_the_scheme_defaulted() {
    // `.invalid` never resolves (RFC 2606), so the run fails without
    // reaching anything, and the hint names the https default.
    let assert = anc()
        .args(["web", "anc-web-audit-nonexistent.invalid"])
        .assert()
        .code(3);
    let err = stderr_of(assert.get_output());
    assert!(err.contains("the scheme defaulted to https"), "{err}");
    assert!(err.contains("sends no plaintext request"), "{err}");
    assert!(!err.contains("http://"), "no hint may suggest http: {err}");

    // An explicit scheme carries no such hint.
    let assert = anc().args(["web", "https://127.0.0.1:9"]).assert().code(3);
    assert!(
        !stderr_of(assert.get_output()).contains("scheme defaulted"),
        "{}",
        stderr_of(assert.get_output())
    );
}

#[test]
fn an_http_target_ends_unreachable_before_any_request() {
    let server = plaintext_site();
    let target = server.url("/");
    let assert = anc().args(["web", &target]).assert().code(3);
    let err = stderr_of(assert.get_output());
    assert!(
        err.contains(&format!(
            "error: {target} is not https, and anc sends no plaintext request."
        )),
        "{err}"
    );
    assert!(err.trim_end().ends_with("exit 3: could not check"), "{err}");

    let assert = anc()
        .args(["web", &target, "--output", "json"])
        .assert()
        .code(3);
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(envelope["kind"], Value::from("runtime"));
    assert_eq!(envelope["error"], Value::from("insecure-scheme"));
    assert_eq!(envelope["value"], Value::from(target.as_str()));
    let https = target.replacen("http://", "https://", 1);
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from(format!("anc web {https} --output json"))
    );

    // A bare target keeps its form, so the next step reads no token either.
    let assert = anc().args([&target, "--output", "json"]).assert().code(3);
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from(format!("anc {https} --output json"))
    );
    assert_eq!(envelope["next_step"]["action"], Value::from("fix-target"));
    assert!(server.hits().is_empty(), "no plaintext request may go out");
}

#[test]
fn a_root_redirecting_to_http_ends_unreachable_without_following() {
    let plaintext = plaintext_site();
    let location = plaintext.url("/");
    let server = common::spawn_https(move |_| {
        common::RawResponse::new(302, &[("location", location.as_str())], b"")
    });
    let target = server.url("/");
    let assert = anc().args(["web", &target]).assert().code(3);
    let err = stderr_of(assert.get_output());
    assert!(
        err.contains(&format!(
            "error: {target} redirects to http, and anc sends no plaintext request."
        )),
        "{err}"
    );
    assert_eq!(server.hits().len(), 1, "the root request alone");
    assert!(plaintext.hits().is_empty(), "the http hop is never taken");
}

#[test]
fn an_invalid_target_and_an_unknown_check_fail_before_any_connection() {
    let server = fixture_site();
    let assert = anc().args(["web", "ftp://example.test/x"]).assert().code(3);
    let err = stderr_of(assert.get_output());
    assert!(
        err.contains("only http and https targets can be audited"),
        "{err}"
    );
    assert!(err.contains("next: anc web --help"), "{err}");

    let assert = anc()
        .args(["web", &host_of(&server), "--check", "no-such-check"])
        .assert()
        .code(2);
    let err = stderr_of(assert.get_output());
    assert!(err.contains("no such check: no-such-check"), "{err}");
    assert!(err.contains("anc emit web-checks"), "{err}");
    assert!(err.trim_end().ends_with("exit 2: usage error"), "{err}");
    assert!(server.hits().is_empty(), "an unknown id must probe nothing");

    let assert = anc()
        .args([
            "web",
            &host_of(&server),
            "--check",
            "no-such-check",
            "--output",
            "json",
        ])
        .assert()
        .code(2);
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(envelope["error"], Value::from("unknown-check"));
    assert_eq!(envelope["next_step"]["action"], Value::from("list-checks"));
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from("anc emit web-checks")
    );
}

#[test]
fn a_retired_check_id_names_its_successor_before_any_connection() {
    let server = fixture_site();
    assert!(!RETIRED_CHECKS.is_empty(), "the registry retires no check");
    for &(retired, successor) in RETIRED_CHECKS {
        let assert = anc()
            .args(["web", &host_of(&server), "--check", retired])
            .assert()
            .code(2);
        let err = stderr_of(assert.get_output());
        assert!(
            err.contains(&format!(
                "{retired} is retired; its successor is {successor}"
            )),
            "{err}"
        );
        assert!(err.trim_end().ends_with("exit 2: usage error"), "{err}");

        let assert = anc()
            .args([
                "web",
                &host_of(&server),
                "--check",
                retired,
                "--output",
                "json",
            ])
            .assert()
            .code(2);
        let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
        assert_eq!(
            envelope["error"],
            Value::from("unknown-check"),
            "{envelope}"
        );
        assert_eq!(envelope["exit_code"], Value::from(2), "{envelope}");
        assert_eq!(envelope["value"], Value::from(retired), "{envelope}");
        assert_eq!(envelope["successor"], Value::from(successor), "{envelope}");
        assert_eq!(envelope["next_step"]["action"], Value::from("list-checks"));
    }
    assert!(server.hits().is_empty(), "a retired id must probe nothing");
}

/// The `next_step` keys, in order, of a failing `--output json` run.
fn next_step_keys(args: &[&str]) -> Vec<String> {
    let output = anc().args(args).output().expect("spawn anc");
    assert!(!output.status.success(), "{output:?}");
    let envelope: Value = serde_json::from_str(stderr_of(&output).trim()).unwrap();
    envelope["next_step"]
        .as_object()
        .unwrap_or_else(|| panic!("no next_step object: {envelope}"))
        .keys()
        .cloned()
        .collect()
}

#[test]
fn anc_web_and_anc_audit_errors_carry_the_same_next_step_keys() {
    let audit = next_step_keys(&["audit", "/nonexistent/anc-target", "--output", "json"]);
    assert_eq!(audit, ["action", "command", "docs"]);
    for web in [
        &["web", "127.0.0.1:9", "--output", "json"][..],
        &["web", "ftp://example.test/x", "--output", "json"][..],
        &[
            "web",
            "127.0.0.1:9",
            "--check",
            "no-such-check",
            "--output",
            "json",
        ][..],
    ] {
        assert_eq!(next_step_keys(web), audit, "{web:?}");
    }
}

#[test]
fn a_metadata_target_is_refused_rather_than_called_silent() {
    for (target, names_it) in [
        ("169.254.169.254", "169.254.0.0/16"),
        (
            "168.63.129.16",
            "168.63.129.16 is a cloud metadata endpoint",
        ),
        (
            "[fd20:ce::254]",
            "[fd20:ce::254] is a cloud metadata endpoint",
        ),
        (
            "metadata.google.internal",
            "cloud metadata hostnames are blocked",
        ),
    ] {
        let output = anc()
            .args(["web", target, "--output", "json"])
            .output()
            .expect("spawn anc");
        assert_eq!(output.status.code(), Some(3), "{target}: {output:?}");
        let envelope: Value = serde_json::from_str(stderr_of(&output).trim()).unwrap();
        assert_eq!(envelope["error"], Value::from("invalid-target"), "{target}");
        assert_eq!(
            envelope["next_step"]["action"],
            Value::from("fix-target"),
            "{target}"
        );
        let message = envelope["message"].as_str().unwrap();
        assert!(message.contains(names_it), "{target}: {message}");
    }
}

#[test]
fn the_web_failure_envelopes_pin_their_bytes() {
    let stderr = |args: &[&str]| stderr_of(&anc().args(args).output().expect("spawn anc"));
    let docs = "https://github.com/brettdavies/agentnative-cli#auditing-a-website";
    assert_eq!(
        stderr(&["web", "127.0.0.1:9", "--output", "json"]),
        format!(
            "{}{docs}{}\n",
            r#"{"kind":"runtime","error":"target-unreachable","message":"https://127.0.0.1:9/ did not answer any probe","exit_code":3,"next_step":{"action":"retry","command":"anc web 127.0.0.1:9 --output json --verbose","docs":""#,
            r#""},"argument":"<TARGET>","value":"https://127.0.0.1:9/"}"#,
        )
    );
    assert_eq!(
        stderr(&["web", "ftp://example.test/x", "--output", "json"]),
        format!(
            "{}{docs}{}\n",
            r#"{"kind":"runtime","error":"invalid-target","message":"cannot audit ftp://example.test/x: unsupported scheme: only http and https targets can be audited","exit_code":3,"next_step":{"action":"fix-target","command":"anc web --help","docs":""#,
            r#""},"argument":"<TARGET>","value":"ftp://example.test/x"}"#,
        )
    );
    assert_eq!(
        stderr(&[
            "web",
            "127.0.0.1:9",
            "--check",
            "no-such-check",
            "--output",
            "json"
        ]),
        format!(
            "{}{docs}{}\n",
            r#"{"kind":"usage","error":"unknown-check","message":"no such check: no-such-check","exit_code":2,"next_step":{"action":"list-checks","command":"anc emit web-checks","docs":""#,
            r#""},"argument":"--check <ID>","value":"no-such-check"}"#,
        )
    );
}

#[test]
fn a_retry_command_quotes_a_target_a_shell_would_split() {
    let assert = anc()
        .args(["web", "https://127.0.0.1:9/?a=1&b=2", "--output", "json"])
        .assert()
        .code(3);
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from("anc web 'https://127.0.0.1:9/?a=1&b=2' --output json --verbose")
    );
}

#[test]
fn a_bare_port_form_that_fails_keeps_its_retry_and_one_envelope() {
    let assert = anc()
        .args(["127.0.0.1:9", "--output", "json"])
        .env("ANC_WEB_TOKEN", "fixture-token")
        .assert()
        .code(3);
    // The whole of stderr parses: a notice ahead of the envelope would break it.
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(envelope["error"], Value::from("target-unreachable"));
    assert_eq!(envelope["next_step"]["action"], Value::from("retry"));
    assert_eq!(
        envelope["next_step"]["command"],
        Value::from("anc 127.0.0.1:9 --output json --verbose")
    );
}

#[test]
fn a_failed_run_prints_no_password_from_its_target() {
    for target in [
        "https://user:secret@127.0.0.1:9/",
        // No scheme, so the URL it runs as has to supply one.
        "user:secret@127.0.0.1:9",
        // Unreadable, so nothing parsed it.
        "https://user:secret@127.0.0.1:99999/",
        "ftp://user:secret@127.0.0.1/",
        // The password holds a delimiter, or a `://` follows it.
        "https://user:se/secret@127.0.0.1:9/",
        "user:secret@127.0.0.1:9/?u=http://x",
        // One slash, so a defaulted scheme would read the password as a path.
        "https:/user:secret@127.0.0.1:9",
    ] {
        for args in [vec!["web", target], vec!["web", target, "--output", "json"]] {
            let assert = anc().args(&args).assert().code(3);
            let err = stderr_of(assert.get_output());
            assert!(!err.contains("secret"), "{err}");
        }
    }
}

#[test]
fn a_missing_path_prints_no_password() {
    for target in [
        "user:secret@127.0.0.1:9",
        "https://user:secret@127.0.0.1:9",
        "https:/user:secret@127.0.0.1:9",
        "me@corp.com:secret@127.0.0.1:9",
    ] {
        for args in [
            vec!["audit", target],
            vec!["audit", target, "--output", "json"],
        ] {
            let assert = anc().args(&args).assert().code(2);
            let err = stderr_of(assert.get_output());
            assert!(err.contains("path does not exist"), "{err}");
            assert!(!err.contains("secret"), "{err}");
        }
    }
}

#[test]
fn a_flag_the_other_verb_declares_says_which_verb_the_token_could_mean() {
    let message = |args: &[&str]| {
        let assert = anc().args(args).assert().code(2);
        let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
        envelope["message"].as_str().unwrap().to_string()
    };
    let to_audit = message(&[
        "anc-web-audit.corp",
        "--no-external-dns",
        "--output",
        "json",
    ]);
    assert!(
        to_audit.contains(
            "if it names a website, `anc web anc-web-audit.corp --no-external-dns --output json` \
             audits it"
        ),
        "{to_audit}"
    );
    let to_web = message(&["anc-web-audit.dev", "--principle", "2", "--output", "json"]);
    assert!(
        to_web.contains(
            "if it names a path, `anc audit ./anc-web-audit.dev --principle 2 --output json` audits it"
        ),
        "{to_web}"
    );
    let unrelated = message(&["anc-web-audit.corp", "--no-such-flag", "--output", "json"]);
    assert!(!unrelated.contains("anc web"), "{unrelated}");

    // A flag's value is not the target.
    let after_a_value = message(&[
        "web",
        "--output",
        "json",
        "anc-web-audit.dev",
        "--principle",
        "2",
    ]);
    assert!(
        after_a_value
            .contains("`anc audit --output json ./anc-web-audit.dev --principle 2` audits it"),
        "{after_a_value}"
    );
    let another_verbs_value = message(&["--principle", "2", "localhost:9", "--output", "json"]);
    assert!(
        !another_verbs_value.contains("./2"),
        "{another_verbs_value}"
    );
    let a_file_value = message(&[".", "--ca-cert", "internal-ca.crt", "--output", "json"]);
    assert!(!a_file_value.contains("anc web"), "{a_file_value}");

    // The command is quoted to run as printed, and a password stays out of it.
    let quoted = message(&[
        "web",
        "localhost?a=1&b=2",
        "--principle",
        "2",
        "--output",
        "json",
    ]);
    assert!(
        quoted.contains("`anc audit './localhost?a=1&b=2' --principle 2 --output json` audits it"),
        "{quoted}"
    );
    let password = message(&[
        "web",
        "user:secret@127.0.0.1:9",
        "--principle",
        "2",
        "--output",
        "json",
    ]);
    assert!(!password.contains("secret"), "{password}");
}

#[test]
fn a_url_in_a_scheme_less_targets_query_is_not_its_scheme() {
    let assert = anc()
        .args(["web", "127.0.0.1:9/?next=https://x", "--output", "json"])
        .assert()
        .code(3);
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    assert_eq!(envelope["error"], Value::from("target-unreachable"));
}

/// `next_step.command` from a failed run, run as printed: still exit 3, with the
/// same variable and stdin in place, rather than a usage error.
fn a_retry_runs(args: &[&str], quiet_env: Option<&str>) -> String {
    let run = |args: Vec<&str>| {
        let mut command = anc();
        command.args(args).write_stdin("token\n");
        if let Some(value) = quiet_env {
            command.env("AGENTNATIVE_QUIET", value);
        }
        command.assert().code(3)
    };
    let assert = run(args.to_vec());
    let envelope: Value = serde_json::from_str(stderr_of(assert.get_output()).trim()).unwrap();
    let printed = envelope["next_step"]["command"]
        .as_str()
        .unwrap()
        .to_string();
    let again = run(printed.split_whitespace().skip(1).collect());
    let stderr = stderr_of(again.get_output());
    let _: Value = serde_json::from_str(stderr.trim())
        .unwrap_or_else(|e| panic!("stderr is not one envelope ({e}): {stderr}"));
    printed
}

#[test]
fn a_retry_runs_as_printed() {
    let target = "127.0.0.1:9";
    for value in ["1", "0", ""] {
        assert_eq!(
            a_retry_runs(&["web", target, "--output", "json"], Some(value)),
            "anc web 127.0.0.1:9 --output json",
            "AGENTNATIVE_QUIET={value:?}"
        );
    }
    assert_eq!(
        a_retry_runs(&["web", "--output", "json", "--", target], None),
        "anc web --output json --verbose -- 127.0.0.1:9"
    );
    assert_eq!(
        a_retry_runs(&["web", target, "--token-stdin", "--output", "json"], None),
        "anc web 127.0.0.1:9 --output json --verbose"
    );
}
