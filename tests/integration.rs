use assert_cmd::Command;
use assert_cmd::assert::OutputAssertExt;
use predicates::prelude::*;

use common::self_audit::{self_audit, self_audit_with_env};

mod common;

/// Helper to build a Command for the anc binary.
fn cmd() -> Command {
    let mut cmd = Command::cargo_bin("anc").expect("binary should exist");
    cmd.env("AGENTNATIVE_HOME_CONFIG", common::empty_home_config());
    cmd
}

/// Helper to get the path to a fixture relative to the project root.
fn fixture_path(name: &str) -> String {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    format!("{manifest_dir}/tests/fixtures/{name}")
}

/// A panic ends a run with a `panic` envelope on stderr rather than an exit code of
/// its own. A debug build, which these tests run, ends the run for a panic in one
/// audit as well, so no row carries one.
fn assert_no_panic(output: &std::process::Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\"error\":\"panic\""),
        "anc panicked: {stderr}"
    );
}

// ── Basic CLI tests ────────────────────────────────────────────────

#[test]
fn test_version() {
    cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("anc"));
}

#[test]
fn test_help() {
    cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage"));
}

// ── Emit subcommand ────────────────────────────────────────────

#[test]
fn test_emit_coverage_matrix_writes_artifacts() {
    let dir = integration_tempdir();
    let md = dir.join("matrix.md");
    let json = dir.join("matrix.json");

    cmd()
        .args([
            "emit",
            "coverage-matrix",
            "--out",
            md.to_str().expect("utf8 path"),
            "--json-out",
            json.to_str().expect("utf8 path"),
        ])
        .assert()
        .success();

    let md_content = std::fs::read_to_string(&md).expect("matrix.md written");
    assert!(md_content.contains("# Coverage Matrix"));
    assert!(md_content.contains("P1: Non-Interactive by Default"));

    let json_content = std::fs::read_to_string(&json).expect("matrix.json written");
    let parsed: serde_json::Value = serde_json::from_str(&json_content).expect("valid JSON");
    assert_eq!(parsed["schema_version"], "0.1");
    assert!(parsed["rows"].as_array().expect("rows array").len() >= 40);
}

#[test]
fn test_emit_coverage_matrix_drift_check_passes_on_committed_artifacts() {
    // Running --check against the committed docs/coverage-matrix.md +
    // coverage/matrix.json must pass. If this fails, the registry or a
    // audit's covers() drifted without the artifacts being regenerated.
    cmd()
        .args(["emit", "coverage-matrix", "--check"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .assert()
        .success();
}

fn integration_tempdir() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "anc-integration-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("create tempdir");
    root
}

// ── Audit subcommand tests ─────────────────────────────────────────

#[test]
fn test_audit_self() {
    // Running against the project root should produce a parseable scorecard.
    // anc passes its own dogfood as of the PR3 cleanup, so exit code is 0;
    // earlier in development it returned 1 (warnings) or 2 (failures). All
    // three are valid signals that the run completed normally — the
    // assertion targets the summary line shape, not a specific verdict.
    let assert = self_audit(&["audit", "."]).assert();

    assert
        .code(predicate::in_iter([0, 1, 2]))
        .stdout(predicate::str::contains("audits:"));
}

#[test]
fn test_audit_json_output() {
    let assert = self_audit(&["audit", ".", "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    assert!(
        parsed.get("results").is_some(),
        "JSON should have 'results' key"
    );
    assert!(
        parsed.get("summary").is_some(),
        "JSON should have 'summary' key"
    );
}

#[test]
fn test_audit_quiet() {
    let normal = self_audit(&["audit", "."]);
    let quiet = self_audit(&["audit", ".", "-q"]);

    let normal_stdout = String::from_utf8_lossy(&normal.stdout);
    let quiet_stdout = String::from_utf8_lossy(&quiet.stdout);

    // Quiet output should be shorter (no PASS/SKIP lines)
    assert!(
        quiet_stdout.len() < normal_stdout.len(),
        "quiet output ({} bytes) should be shorter than normal output ({} bytes)",
        quiet_stdout.len(),
        normal_stdout.len()
    );

    // Quiet output should not contain PASS or SKIP lines
    assert!(
        !quiet_stdout.contains("[PASS]"),
        "quiet output should not contain [PASS] lines"
    );
    assert!(
        !quiet_stdout.contains("[SKIP]"),
        "quiet output should not contain [SKIP] lines"
    );
}

#[test]
fn test_audit_principle_filter() {
    let assert = self_audit(&["audit", ".", "--principle", "3", "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let results = parsed["results"]
        .as_array()
        .expect("results should be an array");

    // All results should be P3, CodeQuality, or ProjectStructure
    for result in results {
        let group = result["group"].as_str().expect("group should be a string");
        assert!(
            group == "P3" || group == "CodeQuality" || group == "ProjectStructure",
            "unexpected group in --principle 3 output: {group}"
        );
    }
}

// ── Error handling tests ───────────────────────────────────────────

#[test]
fn test_audit_nonexistent_path() {
    cmd()
        .args(["audit", "/nonexistent/path/that/does/not/exist"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("error"));
}

#[test]
fn test_audit_bogus_flag() {
    cmd()
        .arg("--bogus-flag")
        .assert()
        .code(2)
        .stderr(predicate::str::is_empty().not());
}

// ── Completions test ───────────────────────────────────────────────

#[test]
fn test_completions_bash() {
    cmd()
        .args(["completions", "bash"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty().not());
}

#[test]
fn test_completions_bash_completes_command_from_path() {
    let output = cmd()
        .args(["completions", "bash"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let script = String::from_utf8(output).expect("completions are UTF-8");
    let block: Vec<&str> = script
        .lines()
        .skip_while(|line| line.trim() != "--command)")
        .take_while(|line| line.trim() != ";;")
        .collect();
    assert!(
        !block.is_empty(),
        "bash completions carry no --command case"
    );
    let block = block.join("\n");
    assert!(
        block.contains("compgen -c") && !block.contains("compgen -f"),
        "--command must complete command names, not files:\n{block}"
    );
}

// ── Environment variable test ──────────────────────────────────────

#[test]
fn test_no_color_env() {
    let assert =
        self_audit_with_env(&["audit", ".", "--output", "json"], &[("NO_COLOR", "1")]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");

    // Should not contain ANSI escape codes
    assert!(
        !json_str.contains("\x1b["),
        "JSON output should not contain ANSI escape codes when NO_COLOR=1"
    );

    // Should still be valid JSON
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON with NO_COLOR=1");
    assert!(
        parsed.get("results").is_some(),
        "JSON should have 'results' key"
    );
}

// ── Fixture tests ──────────────────────────────────────────────────

#[test]
fn test_binary_only_fixture() {
    let path = fixture_path("binary-only/test.sh");

    let assert = cmd().args(["audit", &path]).assert();

    let output = assert.get_output().stdout.clone();
    let stdout = String::from_utf8(output).expect("stdout should be valid UTF-8");

    // Should run behavioral audits (the shell script is an executable)
    assert!(
        stdout.contains("audits:"),
        "output should contain an audits summary line"
    );

    // Should NOT contain source-layer audits since there is no project directory
    assert!(
        !stdout.contains("source"),
        "binary-only fixture should not run source audits; got:\n{stdout}"
    );
}

/// A binary audited on its own has no directory to hold a bundle file, and
/// this one's `--help` declares no `skill` subcommand: the rows conditional
/// on a skill bundle are not applicable, not passes.
#[test]
#[cfg(unix)]
fn test_binary_without_skill_bundle_reports_p8_rows_not_applicable() {
    let path = fixture_path("binary-only/test.sh");
    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();
    let parsed: serde_json::Value =
        serde_json::from_slice(&assert.get_output().stdout).expect("output should be valid JSON");
    let results = parsed["results"].as_array().expect("results array");
    for id in [
        "p8-must-bundle-install",
        "p8-may-install-all",
        "p8-may-bundle-update",
    ] {
        let row = results
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no row for {id}"));
        assert_eq!(row["status"], "n_a", "{row}");
        let evidence = row["evidence"].as_str().unwrap_or_default();
        assert!(evidence.contains("no `skill` subcommand"), "{row}");
    }
}

/// Go `flag`-style help end to end: every name printed with one dash and no
/// double-dash name. `destroy` lists `-force`, which confirms as `--force`
/// does; the top level lists `-version` and no verbose flag, and `-version`
/// is not `-v`.
#[test]
#[cfg(unix)]
fn test_go_flag_help_fixture_reads_single_dash_words_whole() {
    let path = fixture_path("go-flag-help/depot");
    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();
    let parsed: serde_json::Value =
        serde_json::from_slice(&assert.get_output().stdout).expect("output should be valid JSON");
    let results = parsed["results"].as_array().expect("results array");
    let row = |id: &str| {
        results
            .iter()
            .find(|r| r["audit_id"] == id)
            .unwrap_or_else(|| panic!("no row for {id}"))
    };

    let force_yes = row("p5-force-yes");
    assert_eq!(force_yes["status"], "pass", "{force_yes}");
    let verbose = row("p7-verbose");
    assert_eq!(verbose["status"], "warn", "{verbose}");
}

/// A quiet flag shown only in a usage line is not a declared flag: the
/// `p7-quiet` row warns, says what was searched, and is one of the warns the
/// `audience` label counts.
#[test]
#[cfg(unix)]
fn test_usage_line_flag_is_not_a_declared_quiet_flag() {
    let path = fixture_path("handwritten-help/quill");
    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();
    let parsed: serde_json::Value =
        serde_json::from_slice(&assert.get_output().stdout).expect("output should be valid JSON");
    let results = parsed["results"].as_array().expect("results array");
    let row = |id: &str| {
        results
            .iter()
            .find(|r| r["audit_id"] == id)
            .unwrap_or_else(|| panic!("no row for {id}"))
    };

    let quiet = row("p7-quiet");
    assert_eq!(quiet["status"], "warn", "{quiet}");
    assert_eq!(
        quiet["evidence"],
        "no option definition in --help declares --quiet or -q; a flag named only in a usage line does not count."
    );

    let signal_warns = [
        "p1-non-interactive",
        "p2-json-output",
        "p7-quiet",
        "p6-no-color-behavioral",
    ]
    .iter()
    .filter(|id| row(id)["status"] == "warn")
    .count();
    let label = match signal_warns {
        0..=1 => "agent-optimized",
        2 => "mixed",
        _ => "human-primary",
    };
    assert_eq!(parsed["audience"], label, "{signal_warns} signal warn(s)");
}

/// A hand-written `Common commands:` block whose entries all lead with the
/// tool name is graded on its real subcommands: the example audit names
/// them, the naming audit evaluates them, and `format` is not mistaken for
/// a destructive verb.
#[test]
#[cfg(unix)]
fn test_handwritten_help_fixture_reports_real_subcommands() {
    let path = fixture_path("handwritten-help/tally");
    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();
    let parsed: serde_json::Value =
        serde_json::from_slice(&assert.get_output().stdout).expect("output should be valid JSON");
    let results = parsed["results"].as_array().expect("results array");
    let row = |id: &str| {
        results
            .iter()
            .find(|r| r["audit_id"] == id)
            .unwrap_or_else(|| panic!("no row for {id}"))
    };

    let examples = row("p3-subcommand-examples");
    assert_eq!(examples["status"], "fail", "{examples}");
    let evidence = examples["evidence"].as_str().expect("fail evidence");
    for name in [
        "count", "list", "show", "format", "report", "config", "server",
    ] {
        assert!(evidence.contains(name), "{name} missing from: {evidence}");
    }
    assert!(
        !evidence.contains("tally") && !evidence.contains("Launch"),
        "tool name or description word leaked into names: {evidence}"
    );
    assert_ne!(row("p6-standard-names")["status"], "skip");
    let prefix = row("p3-unprefixed-command-list");
    assert_eq!(prefix["status"], "warn", "{prefix}");
    let prefix_evidence = prefix["evidence"].as_str().expect("warn evidence");
    assert!(
        prefix_evidence.contains("`tally count <path>`") && !prefix_evidence.contains("`tally `"),
        "prefix evidence should name prefixed entries and not the bare invocation: {prefix_evidence}"
    );
    assert!(
        prefix_evidence.contains("and 2 more"),
        "seven offenders, five quoted: {prefix_evidence}"
    );
    assert_eq!(
        row("p5-force-yes")["status"],
        "skip",
        "{}",
        row("p5-force-yes")
    );
}

#[test]
fn test_source_only_fixture() {
    let path = fixture_path("source-only");

    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let results = parsed["results"]
        .as_array()
        .expect("results should be an array");

    // Should have source and project audits but no behavioral audits
    let has_source = results
        .iter()
        .any(|r| r["layer"].as_str() == Some("source"));
    let has_project = results
        .iter()
        .any(|r| r["layer"].as_str() == Some("project"));
    let has_behavioral = results
        .iter()
        .any(|r| r["layer"].as_str() == Some("behavioral"));

    assert!(has_source, "source-only fixture should have source audits");
    assert!(
        has_project,
        "source-only fixture should have project audits"
    );
    assert!(
        !has_behavioral,
        "source-only fixture should NOT have behavioral audits"
    );
}

#[test]
fn test_hostile_utf8_evidence_fixture_audits_to_a_scorecard() {
    let path = fixture_path("hostile-utf8-evidence");

    let output = cmd()
        .args(["audit", &path, "--source", "--output", "json"])
        .output()
        .expect("anc should run");
    assert_no_panic(&output);

    let json_str = String::from_utf8(output.stdout).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let clamping = parsed["results"]
        .as_array()
        .expect("results should be an array")
        .iter()
        .find(|r| r["audit_id"] == "p7-output-clamping")
        .expect("output-clamping row should be present");

    assert_eq!(clamping["status"], "warn", "row: {clamping}");
    let evidence = clamping["evidence"]
        .as_str()
        .expect("warn row carries evidence");
    assert!(
        evidence.contains("..."),
        "multi-byte matched text is previewed, not aborted on: {evidence}"
    );
}

#[test]
fn test_broken_fixture() {
    let path = fixture_path("broken-rust");

    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let results = parsed["results"]
        .as_array()
        .expect("results should be an array");

    // Should have failures — broken-rust has .unwrap(), naked println, etc.
    let fail_count = results
        .iter()
        .filter(|r| r["status"].as_str() == Some("fail"))
        .count();
    let warn_count = results
        .iter()
        .filter(|r| r["status"].as_str() == Some("warn"))
        .count();

    assert!(
        fail_count + warn_count > 0,
        "broken-rust fixture should have failures or warnings, got 0"
    );
}

#[test]
fn test_perfect_fixture() {
    let path = fixture_path("perfect-rust");

    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let summary = &parsed["summary"];
    let fail_count = summary["fail"].as_u64().unwrap_or(999);
    let error_count = summary["error"].as_u64().unwrap_or(999);

    assert_eq!(fail_count, 0, "perfect-rust fixture should have 0 failures");
    assert_eq!(error_count, 0, "perfect-rust fixture should have 0 errors");
}

#[test]
fn test_cfg_test_edge_cases_fixture_flags_only_production_unwraps() {
    // End-to-end coverage of the code-unwrap audit's cfg-gate exemption logic
    // through the full parse -> walk -> AuditResult -> scorecard pipeline.
    // Unit tests in src/audits/source/rust/unwrap.rs cover the parser in
    // isolation; this test wires the parser to a real project on disk and
    // checks that the scorecard reflects the polarity-correct behavior fixed
    // in PR #80.
    //
    // Expected evidence (pinned to the fixture's current layout — see
    // tests/fixtures/cfg-test-edge-cases/src/lib.rs):
    //   - line 20: production_path()              (no cfg gate)
    //   - line 25: production_only_path()         (#[cfg(not(test))])
    // Exempted (must NOT appear in evidence):
    //   - line 30: test_only_helper()             (#[cfg(test)])
    //   - line 37: tests::unit()                  (inside #[cfg(test)] mod)
    let lines = code_unwrap_evidence("cfg-test-edge-cases", &[]);
    let evidence = lines.join("\n");
    assert_eq!(
        lines.len(),
        2,
        "evidence must list exactly two unwraps (production_path + cfg(not(test)) production_only_path), got: {evidence}",
    );

    let has_production_path = lines
        .iter()
        .any(|l| l.contains("/lib.rs:20:") && l.contains("maybe().unwrap()"));
    let has_production_only_path = lines
        .iter()
        .any(|l| l.contains("/lib.rs:25:") && l.contains("maybe().unwrap()"));
    assert!(
        has_production_path,
        "evidence must flag production_path at lib.rs:20: {evidence}",
    );
    assert!(
        has_production_only_path,
        "evidence must flag the cfg(not(test)) production_only_path at lib.rs:25 (PR #80 regression guard): {evidence}",
    );

    // The two cfg(test) cases live at lib.rs:30 and lib.rs:37 in the fixture;
    // neither must appear in evidence.
    for forbidden in [":30:", ":37:"] {
        assert!(
            !evidence.contains(forbidden),
            "cfg(test)-exempt line {forbidden} leaked into evidence: {evidence}",
        );
    }
}

/// `code-unwrap` evidence lines for a fixture, through the real CLI.
fn code_unwrap_evidence(fixture: &str, extra_args: &[&str]) -> Vec<String> {
    let path = fixture_path(fixture);
    let mut args = vec!["audit", &path, "--output", "json"];
    args.extend_from_slice(extra_args);

    let assert = cmd().args(&args).assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let code_unwrap = parsed["results"]
        .as_array()
        .expect("results should be an array")
        .iter()
        .find(|r| r["id"].as_str() == Some("code-unwrap"))
        .expect("results should include a code-unwrap row")
        .clone();

    assert_eq!(
        code_unwrap["status"].as_str(),
        Some("fail"),
        "code-unwrap must fail on the {fixture} fixture: {code_unwrap}",
    );

    code_unwrap["evidence"]
        .as_str()
        .expect("code-unwrap fail must carry an evidence string")
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn test_multi_file_evidence_follows_path_order_on_every_run() {
    // Five files each call `std::process::exit`, so a per-process file order
    // would match path order about once in 120 runs.
    let path = fixture_path("multi-file-evidence");
    let expected = ["alpha.rs", "bravo.rs", "charlie.rs", "delta.rs", "echo.rs"];
    for run in 0..2 {
        let output = cmd()
            .args(["audit", &path, "--source", "--output", "json"])
            .output()
            .expect("anc should run");
        let parsed: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("output should be valid JSON");
        let row = parsed["results"]
            .as_array()
            .expect("results should be an array")
            .iter()
            .find(|r| r["id"].as_str() == Some("p4-process-exit"))
            .expect("results should include a p4-process-exit row");
        let files: Vec<String> = row["evidence"]
            .as_str()
            .expect("p4-process-exit fail must carry evidence")
            .lines()
            .map(|line| {
                let location = line.split(':').next().expect("evidence line has a path");
                location.rsplit('/').next().unwrap_or(location).to_string()
            })
            .collect();
        assert_eq!(files, expected, "run {run}: evidence out of path order");
    }
}

/// `anc audit <path> --source --output json` with `envs` and `args`: the exit
/// code and the scorecard with the run's invocation and timing removed.
fn masked_source_scorecard(
    path: &str,
    envs: &[(&str, &str)],
    args: &[&str],
) -> (Option<i32>, serde_json::Value) {
    let output = cmd()
        .envs(envs.iter().copied())
        .args(["audit", path, "--source", "--output", "json"])
        .args(args)
        .output()
        .expect("anc should run");
    let mut card: serde_json::Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("scorecard JSON: {e}; {output:?}"));
    let run = card["run"].as_object_mut().expect("run block");
    for key in ["invocation", "started_at", "duration_ms"] {
        run.remove(key);
    }
    (output.status.code(), card)
}

#[test]
fn test_source_scorecard_is_the_same_at_every_worker_count() {
    for fixture in ["multi-file-evidence", "multi-file-python"] {
        let path = fixture_path(fixture);
        let at = |jobs: &str| masked_source_scorecard(&path, &[("AGENTNATIVE_JOBS", jobs)], &[]);
        let one = at("1");
        assert_eq!(at("2"), one, "{fixture}: 2 workers");
        assert_eq!(at("8"), one, "{fixture}: 8 workers");
    }
}

#[test]
fn test_agentnative_jobs_sets_jobs_and_the_flag_overrides_it() {
    let path = fixture_path("multi-file-evidence");
    let from_env = cmd()
        .env("AGENTNATIVE_JOBS", "0")
        .args(["audit", &path, "--source", "--output", "json"])
        .output()
        .expect("anc should run");
    assert_eq!(from_env.status.code(), Some(2), "{from_env:?}");
    let envelope: serde_json::Value =
        serde_json::from_slice(&from_env.stderr).expect("usage envelope on stderr");
    assert_eq!(envelope["argument"], "--jobs <N>", "{envelope}");

    let (_, card) = masked_source_scorecard(&path, &[("AGENTNATIVE_JOBS", "0")], &["--jobs", "2"]);
    assert!(card["results"].is_array(), "the flag wins: {card}");
}

#[test]
fn test_jobs_zero_is_a_usage_error_before_any_audit_runs() {
    let path = fixture_path("multi-file-evidence");
    let output = cmd()
        .args([
            "audit", &path, "--source", "--output", "json", "--jobs", "0",
        ])
        .output()
        .expect("anc should run");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "no scorecard: {output:?}");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stderr).expect("usage envelope on stderr");
    assert_eq!(envelope["error"], "value-validation", "{envelope}");
    assert_eq!(envelope["argument"], "--jobs <N>", "{envelope}");
}

/// Relies on an 8 MiB main-thread stack, which Windows does not give.
#[test]
#[cfg(unix)]
fn test_deeply_nested_file_audits_the_same_on_a_worker_thread() {
    // code-unwrap's walk recurses once per tree level: in a debug build 4000
    // nested parentheses need about 4 MiB of stack, over a spawned thread's
    // 2 MiB default and well under the main thread's 8 MiB.
    let depth = 4000;
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(tmp.path().join("src")).expect("src dir");
    std::fs::write(
        tmp.path().join("Cargo.toml"),
        "[package]\nname = \"deep\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    std::fs::write(tmp.path().join("src/main.rs"), "mod deep;\nfn main() {}\n")
        .expect("write main.rs");
    let nested = format!(
        "pub fn f(x: Option<u8>) -> u8 {{\n    {}x.unwrap(){}\n}}\n",
        "(".repeat(depth),
        ")".repeat(depth)
    );
    std::fs::write(tmp.path().join("src/deep.rs"), nested).expect("write deep.rs");

    let path = tmp.path().to_str().expect("utf8 path");
    let (one_code, one) = masked_source_scorecard(path, &[], &["--jobs", "1"]);
    let (two_code, two) = masked_source_scorecard(path, &[], &["--jobs", "2"]);
    assert_eq!(two_code, one_code);
    assert_eq!(two, one);
    let unwrap = one["results"]
        .as_array()
        .expect("results")
        .iter()
        .find(|row| row["id"] == "code-unwrap")
        .expect("a code-unwrap row");
    assert!(
        unwrap["evidence"]
            .as_str()
            .is_some_and(|evidence| evidence.contains("deep.rs:2:")),
        "the nested call is reported: {unwrap}"
    );
}

#[test]
fn test_macro_interiors_fixture_reports_only_genuine_calls() {
    // End-to-end coverage of the macro-interior matcher through the full
    // parse -> walk -> re-parse -> AuditResult -> scorecard pipeline. Unit tests
    // in src/audits/source/rust/macro_interior.rs cover the re-parse in
    // isolation; this drives a real project on disk.
    //
    // Pinned to tests/fixtures/macro-interiors/src/lib.rs. Reported:
    //   -  9:23 v.unwrap()      single-line write!, call on the interior's first line
    //   - 20:9  v.unwrap()      multi-line write!, call after the interior's first newline
    //   - 26:37 v.unwrap()      nested write!/format!, reported once
    //   - 30:28 load().unwrap() thread_local!, an item-position macro body
    //   - 95:39 v.unwrap()      json! key-value pair, read through the colon
    //   - 101:35 v.unwrap()     three nesting levels, recovered in one pass
    //   - 107:23 a.unwrap().unwrap()  a chain, keyed to one row by position
    // Clean (must NOT appear):
    //   - 34 string literal, 38 raw string, 43 comment,
    //   - 50-53 unwrap_or / unwrap_or_else / unwrap_err / expect,
    //   - 58 macro_rules! fragment,
    //   - 78-79 stringify! / concat!, whose arguments are tokens,
    //   - 87 a macro_rules! transcriber nested in cfg_if!
    // Gated by #[cfg(test)], so default-exempt:
    //   - 67 assert_eq!(v.unwrap(), 1)
    let evidence = code_unwrap_evidence("macro-interiors", &[]);

    let reported: Vec<(&str, &str)> = vec![
        ("/lib.rs:9:23", "v.unwrap()"),
        ("/lib.rs:20:9", "v.unwrap()"),
        ("/lib.rs:26:37", "v.unwrap()"),
        ("/lib.rs:30:28", "load().unwrap()"),
        ("/lib.rs:95:39", "v.unwrap()"),
        ("/lib.rs:101:35", "v.unwrap()"),
        ("/lib.rs:107:23", "a.unwrap().unwrap()"),
    ];
    assert_eq!(
        evidence.len(),
        reported.len(),
        "unexpected finding count: {evidence:#?}",
    );
    for (location, text) in &reported {
        assert!(
            evidence
                .iter()
                .any(|l| l.contains(location) && l.ends_with(text)),
            "evidence must flag {location} as {text}: {evidence:#?}",
        );
    }

    // A column is as load-bearing as a line here: the interior's start column
    // applies to its own first line and nothing after the first newline, so an
    // inverted rule reports the wrong character on exactly the multi-line
    // macros this matcher exists to catch.
    for forbidden in [
        ":34:", ":38:", ":43:", ":50:", ":51:", ":52:", ":53:", ":58:", ":67:", ":78:", ":79:",
        ":87:",
    ] {
        assert!(
            !evidence.iter().any(|l| l.contains(forbidden)),
            "line {forbidden} must stay unreported: {evidence:#?}",
        );
    }
}

#[test]
fn test_macro_interiors_fixture_include_tests_lifts_the_gate() {
    let evidence = code_unwrap_evidence("macro-interiors", &["--include-tests"]);

    assert_eq!(
        evidence.len(),
        8,
        "--include-tests must add the cfg(test)-gated assert_eq!: {evidence:#?}",
    );
    assert!(
        evidence
            .iter()
            .any(|l| l.contains("/lib.rs:67:20") && l.ends_with("v.unwrap()")),
        "the gated macro argument at lib.rs:67 must appear with --include-tests: {evidence:#?}",
    );
    // Lifting the gate must not relax the matcher: the literals and the
    // sibling method names stay clean.
    for forbidden in [
        ":34:", ":38:", ":43:", ":50:", ":52:", ":58:", ":78:", ":87:",
    ] {
        assert!(
            !evidence.iter().any(|l| l.contains(forbidden)),
            "line {forbidden} must stay unreported under --include-tests: {evidence:#?}",
        );
    }
}

// ── Bare invocation test ──────────────────────────────────────────

#[test]
fn test_bare_invocation_prints_help() {
    // Bare invocation (no subcommand) must print help and exit 0, not run `audit .`.
    // This is enforced by clap's arg_required_else_help and is critical for safe
    // dogfooding — without it, NonInteractiveAudit's bare probe triggers a full
    // recursive audit suite.
    cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Usage"));
}

// ── Default subcommand tests ──────────────────────────────────────
//
// `anc .` should behave like `anc audit .` via pre-parse injection.
// The injection must NOT fire for bare invocation, --help, or --version.

#[test]
fn test_default_subcommand_dot_matches_explicit_audit() {
    // `anc .` and `anc audit .` must produce the same JSON scorecard.
    let implicit = self_audit(&[".", "--output", "json"]);
    let explicit = self_audit(&["audit", ".", "--output", "json"]);

    assert_eq!(
        implicit.status.code(),
        explicit.status.code(),
        "exit codes must match"
    );

    let implicit_json: serde_json::Value =
        serde_json::from_slice(&implicit.stdout).expect("implicit output must be valid JSON");
    let explicit_json: serde_json::Value =
        serde_json::from_slice(&explicit.stdout).expect("explicit output must be valid JSON");

    assert_eq!(
        implicit_json["summary"], explicit_json["summary"],
        "summaries from implicit and explicit invocations must match"
    );
}

#[test]
fn test_default_subcommand_preserves_global_flag_before_path() {
    // `anc -q .` — global flag precedes the path argument.
    self_audit(&["-q", "."])
        .assert()
        .code(predicate::in_iter([0, 1, 2]))
        .stdout(predicate::str::contains("[PASS]").not())
        .stdout(predicate::str::contains("[SKIP]").not());
}

#[test]
fn test_default_subcommand_preserves_global_long_flag_before_path() {
    // `anc --quiet .` — long-form global flag precedes the path.
    self_audit(&["--quiet", "."])
        .assert()
        .code(predicate::in_iter([0, 1, 2]))
        .stdout(predicate::str::contains("[PASS]").not());
}

#[test]
fn test_default_subcommand_passes_trailing_flags_through() {
    // `anc . --output json` — the injected subcommand must carry trailing flags.
    let assert = self_audit(&[".", "--output", "json"]).assert();
    let output = assert.get_output().stdout.clone();
    let parsed: serde_json::Value =
        serde_json::from_slice(&output).expect("output should be valid JSON");
    assert!(parsed.get("results").is_some());
    assert!(parsed.get("summary").is_some());
}

#[test]
fn test_default_subcommand_rejects_nonexistent_path() {
    // `anc /nonexistent/path` — injection runs, clap parses, discover errors.
    cmd()
        .arg("/nonexistent/path/that/does/not/exist")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("error"));
}

#[test]
fn test_default_subcommand_does_not_fire_for_bare_flags() {
    // `anc --help` — no injection; clap renders top-level help.
    cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage"));
}

#[test]
fn test_default_subcommand_does_not_fire_for_version() {
    // `anc --version` — no injection; clap prints version.
    cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("anc"));
}

#[test]
fn test_explicit_subcommand_still_works() {
    // `anc audit .` — must still pass through unchanged.
    self_audit(&["audit", "."])
        .assert()
        .code(predicate::in_iter([0, 1, 2]))
        .stdout(predicate::str::contains("audits:"));
}

// ── --command flag tests ──────────────────────────────────────────
//
// `anc --command <name>` resolves a binary from PATH and runs
// behavioral-only audits against it.

#[test]
fn test_command_flag_resolves_path_and_runs_behavioral_only() {
    // `anc audit --command ls` — runs behavioral audits against /bin/ls.
    // ls is on every POSIX system, so this is safe to rely on in CI.
    #[cfg(unix)]
    {
        let assert = cmd()
            .args(["audit", "--command", "ls", "--output", "json"])
            .assert();
        let output = assert.get_output().stdout.clone();
        let parsed: serde_json::Value =
            serde_json::from_slice(&output).expect("output should be valid JSON");
        let results = parsed["results"]
            .as_array()
            .expect("results should be an array");
        assert!(!results.is_empty(), "should have behavioral results");
        // Behavioral-only: no source or project layers.
        for r in results {
            let layer = r["layer"].as_str().unwrap_or("");
            assert_eq!(
                layer, "behavioral",
                "--command should produce only behavioral results, got {layer}"
            );
        }
    }
}

/// `anc audit --help` prints the exit table `anc web` shares, byte for
/// byte, so an agent reading either verb's help branches on the same codes.
#[test]
fn test_audit_help_prints_the_shared_exit_table() {
    let assert = cmd().args(["audit", "--help"]).assert().code(0);
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert!(
        stdout.contains(agentnative::exit_codes::EXIT_TABLE),
        "`anc audit --help` lacks the shared exit table:\n{stdout}"
    );
}

/// The text report closes by naming the code the process returns.
#[test]
fn test_audit_text_report_closes_on_the_exit_code_it_returns() {
    #[cfg(unix)]
    {
        let assert = cmd().args(["audit", "--command", "ls"]).assert();
        let code = assert.get_output().status.code().expect("an exit code");
        let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
        let last = stdout
            .lines()
            .rev()
            .find(|l| !l.is_empty())
            .unwrap_or_default();
        assert!(
            last.starts_with(&format!("exit {code}: ")),
            "the report's last line does not name exit {code}:\n{stdout}"
        );
    }
}

#[test]
fn test_text_and_json_agree_on_row_count_and_exit_code() {
    // Parity guard for the text-renderer fix: the default text view and the
    // JSON view must derive the same per-row set from one pipeline. If
    // main::run ever feeds the text renderer raw probe results again, the
    // text row count (probe-keyed) diverges from JSON results.len()
    // (requirement-keyed), and the two exit codes can disagree. ls is on
    // every POSIX system, so this is safe to rely on in CI.
    #[cfg(unix)]
    {
        let json_assert = cmd()
            .args(["audit", "--command", "ls", "--output", "json"])
            .assert();
        let json_exit = json_assert.get_output().status.code();
        let json_out = json_assert.get_output().stdout.clone();
        let parsed: serde_json::Value =
            serde_json::from_slice(&json_out).expect("output should be valid JSON");
        let json_rows = parsed["results"]
            .as_array()
            .expect("results should be an array")
            .len();

        let text_assert = cmd().args(["audit", "--command", "ls"]).assert();
        let text_exit = text_assert.get_output().status.code();
        let text_out = String::from_utf8(text_assert.get_output().stdout.clone())
            .expect("text output should be utf8");
        // Status-prefixed rows are the only lines that open with two spaces
        // then a bracket; group headers, the summary, evidence (deeper
        // indent), and the badge hint do not.
        let text_rows = text_out.lines().filter(|l| l.starts_with("  [")).count();

        assert_eq!(
            text_rows, json_rows,
            "text row count must equal JSON results.len(); text output:\n{text_out}",
        );
        assert_eq!(
            text_exit, json_exit,
            "exit code must agree between text and JSON modes",
        );
    }
}

#[test]
fn test_command_flag_via_default_subcommand() {
    // `anc --command ls` — default-subcommand injection yields
    // `anc audit --command ls` which runs behavioral audits.
    #[cfg(unix)]
    {
        cmd()
            .args(["--command", "ls"])
            .assert()
            .code(predicate::in_iter([0, 1, 2]))
            .stdout(predicate::str::contains("audits:"));
    }
}

#[test]
fn test_command_flag_unknown_binary_errors() {
    cmd()
        .args(["audit", "--command", "this-binary-does-not-exist-xyz-12345"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "command 'this-binary-does-not-exist-xyz-12345' not found on PATH",
        ));
}

/// The `next_step` of every unusable-target envelope.
fn audit_fix_target_step() -> serde_json::Value {
    serde_json::json!({
        "action": "fix-target",
        "command": "anc audit --help",
        "docs": CLI_REFERENCE_DOCS,
    })
}

#[test]
fn a_missing_audit_path_is_path_not_found_with_the_path_as_given() {
    let dir = tempfile::tempdir().expect("tempdir");
    let envelope = error_envelope_of(cmd().current_dir(dir.path()).args([
        "audit",
        "./missing",
        "--output",
        "json",
    ]));

    assert_eq!(envelope["exit_code"], 2, "{envelope}");
    assert_eq!(envelope["error"], "path-not-found", "{envelope}");
    assert_eq!(envelope["path"], "./missing", "{envelope}");
    assert_eq!(envelope["kind"], "usage", "{envelope}");
    assert_eq!(envelope["next_step"], audit_fix_target_step(), "{envelope}");
}

/// A name no file on this platform can have names no file: a name longer than
/// a file name may be here, as `host:port` is on Windows.
#[test]
fn a_name_no_file_can_have_is_path_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let name = "a".repeat(300);
    let envelope = error_envelope_of(cmd().current_dir(dir.path()).args([
        "audit",
        name.as_str(),
        "--output",
        "json",
    ]));
    assert_eq!(envelope["error"], "path-not-found", "{envelope}");
    assert_eq!(envelope["path"], name.as_str(), "{envelope}");
}

#[test]
fn a_command_not_on_path_is_command_not_found_with_the_name() {
    let envelope = error_envelope(&[
        "audit",
        "--command",
        "this-binary-does-not-exist-xyz-12345",
        "--output",
        "json",
    ]);

    assert_eq!(envelope["exit_code"], 2, "{envelope}");
    assert_eq!(envelope["error"], "command-not-found", "{envelope}");
    assert_eq!(
        envelope["command"], "this-binary-does-not-exist-xyz-12345",
        "{envelope}"
    );
    assert_eq!(envelope["kind"], "usage", "{envelope}");
    assert_eq!(envelope["next_step"], audit_fix_target_step(), "{envelope}");
}

#[test]
#[cfg(unix)]
fn a_file_without_execute_permission_is_path_not_executable_with_the_path_as_given() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "text").expect("write file");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    let envelope = error_envelope_of(cmd().current_dir(dir.path()).args([
        "audit",
        "./notes.txt",
        "--output",
        "json",
    ]));

    assert_eq!(envelope["exit_code"], 2, "{envelope}");
    assert_eq!(envelope["error"], "path-not-executable", "{envelope}");
    assert_eq!(envelope["path"], "./notes.txt", "{envelope}");
    assert_eq!(envelope["kind"], "usage", "{envelope}");
    assert_eq!(envelope["next_step"], audit_fix_target_step(), "{envelope}");
}

#[test]
fn test_command_flag_conflicts_with_path() {
    // `anc audit --command ls .` — clap rejects both arguments.
    self_audit(&["audit", "--command", "ls", "."])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("cannot be used with"));
}

#[test]
fn test_command_flag_appears_in_help() {
    cmd()
        .args(["audit", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--command"));
}

#[test]
fn test_command_flag_conflicts_with_source() {
    // `--command` and `--source` are contradictory: --command targets a binary
    // (no source code available); --source asks to skip behavioral and run
    // source-only. Clap rejects the combination at parse time.
    cmd()
        .args(["audit", "--command", "ls", "--source"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("cannot be used with"));
}

// ── help subcommand ──────────────────────────────────────────────
//
// `anc help` and `anc help <subcommand>` are clap-auto-generated and the
// universal CLI convention (cargo, git, npm, kubectl, gh, docker). The
// default-subcommand injection must NOT swallow `help` as a path.

#[test]
fn test_help_subcommand_works() {
    cmd()
        .arg("help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage"));
}

#[test]
fn test_help_subcommand_with_target() {
    cmd()
        .args(["help", "audit"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Resolve a command from PATH"));
}

// ── No-positional flag-only invocations ──────────────────────────
//
// Subcommand-scoped flags imply `audit` even with no positional argument.
// Top-level flags do not — `anc -q` prints help and exits 2 (not panic).

#[test]
fn test_quiet_flag_alone_exits_2_not_panic() {
    // `anc -q` names no subcommand, so the None arm prints help and exits 2.
    cmd()
        .arg("-q")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Usage"));
}

#[test]
fn test_quiet_long_flag_alone_exits_2() {
    cmd()
        .arg("--quiet")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Usage"));
}

#[test]
fn test_subcommand_flag_alone_injects_audit() {
    // `anc --command ls` — no positional, but `--command` is subcommand-scoped
    // so injection fires. Without this, clap would reject `--command` at the
    // top level.
    #[cfg(unix)]
    {
        cmd()
            .args(["--command", "ls"])
            .assert()
            .code(predicate::in_iter([0, 1, 2]))
            .stdout(predicate::str::contains("audits:"));
    }
}

// ── Flag-value pairing ───────────────────────────────────────────
//
// Tokens following a value-taking flag are values, NOT subcommand candidates.
// `anc --command audit` must resolve "audit" as a binary name on PATH,
// not route to the explicit `audit` subcommand.

#[test]
fn test_command_flag_value_matching_subcommand_name() {
    // `anc --command emit`: `emit` is the value of `--command`. Should try
    // to resolve a binary named "emit" on PATH and surface a clean "not
    // found" error. `emit` rather than `audit`, which macOS ships as
    // `/usr/sbin/audit`.
    cmd()
        .args(["--command", "emit"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("command 'emit' not found on PATH"));
}

// ── POSIX `--` separator ─────────────────────────────────────────

#[test]
fn test_double_dash_separator_with_path() {
    // `anc -- .` should run audit against `.` (POSIX convention treats
    // everything after `--` as positional).
    self_audit(&["--", "."])
        .assert()
        .code(predicate::in_iter([0, 1, 2]))
        .stdout(predicate::str::contains("audits:"));
}

#[test]
fn test_explicit_completions_subcommand_still_works() {
    // `anc completions bash` — must pass through, not be treated as default subcommand.
    cmd()
        .args(["completions", "bash"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty().not());
}

// ── Python fixture tests ────────────────────────────────────────

#[test]
fn test_broken_python_fixture() {
    let path = fixture_path("broken-python");

    let assert = cmd().args(["audit", &path, "--output", "json"]).assert();

    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("stdout should be valid UTF-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("output should be valid JSON");

    let results = parsed["results"]
        .as_array()
        .expect("results should be an array");

    // Should have source-layer audits
    let has_source = results
        .iter()
        .any(|r| r["layer"].as_str() == Some("source"));
    assert!(
        has_source,
        "broken-python fixture should have source audits"
    );

    // Should have at least one failure
    let fail_count = results
        .iter()
        .filter(|r| r["status"].as_str() == Some("fail"))
        .count();
    assert!(
        fail_count > 0,
        "broken-python fixture should have at least one failure, got 0"
    );

    // Specifically audit bare-except fires
    let has_bare_except = results.iter().any(|r| {
        r["id"].as_str() == Some("code-bare-except") && r["status"].as_str() == Some("fail")
    });
    assert!(
        has_bare_except,
        "broken-python fixture should trigger code-bare-except audit"
    );
}

#[test]
fn test_mixed_language_source_pass_folds_shared_audits() {
    // Rust and Python each run an audit under these ids. A source audit that
    // takes findings its language was never prepared with trips a debug
    // assertion, which this debug binary turns into a panic.
    let path = fixture_path("mixed-no-root");
    let output = cmd()
        .args(["audit", &path, "--source", "--output", "json"])
        .output()
        .expect("anc should run");

    assert_no_panic(&output);

    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("output should be valid JSON");
    let results = parsed["results"]
        .as_array()
        .expect("results should be an array");
    for audit_id in ["p6-no-color", "p4-enumerate-valid-set", "p6-sigterm"] {
        let rows = results
            .iter()
            .filter(|r| r["audit_id"].as_str() == Some(audit_id))
            .count();
        assert_eq!(rows, 1, "{audit_id} must fold into one row, got {rows}");
    }
}

// ── p8-should-bundle-exists rows ───────────────────────────────────

const BUNDLE_WITH_FRONTMATTER: &str = "---\nname: tool\n---\n\n# tool\n";

/// The `(audit_id, status)` of every `p8-should-bundle-exists` row anc reports
/// for a directory holding `files`.
fn bundle_rows(files: &[(&str, &str)], flags: &[&str]) -> Vec<(String, String)> {
    let dir = integration_tempdir();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).expect("write repo file");
    }
    let output = cmd()
        .arg("audit")
        .arg(&dir)
        .args(flags)
        .args(["--output", "json"])
        .output()
        .expect("spawn anc");
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON scorecard");
    parsed["results"]
        .as_array()
        .expect("results array")
        .iter()
        .filter(|row| row["id"] == "p8-should-bundle-exists")
        .map(|row| {
            (
                row["audit_id"].as_str().expect("audit_id").to_string(),
                row["status"].as_str().expect("status").to_string(),
            )
        })
        .collect()
}

#[test]
fn bundle_requirement_gets_one_row_from_p8_bundle_exists() {
    let cases: [(&[(&str, &str)], &str); 4] = [
        (&[("SKILL.md", BUNDLE_WITH_FRONTMATTER)], "pass"),
        (&[("AGENTS.md", BUNDLE_WITH_FRONTMATTER)], "pass"),
        (&[("AGENTS.md", "# tool\n")], "warn"),
        (&[("README.md", "# tool\n")], "opt_out"),
    ];
    for (files, status) in cases {
        assert_eq!(
            bundle_rows(files, &[]),
            [("p8-bundle-exists".to_string(), status.to_string())],
            "repo files: {files:?}"
        );
    }
}

#[test]
fn principle_6_reports_no_row_for_the_bundle_requirement() {
    let rows = bundle_rows(
        &[("SKILL.md", BUNDLE_WITH_FRONTMATTER)],
        &["--principle", "6"],
    );
    assert!(rows.is_empty(), "rows under --principle 6: {rows:?}");
}

/// Convention enforcement: audit_x() functions must return AuditStatus, not AuditResult.
///
/// The Audit trait's run() method is the sole constructor of AuditResult. If audit_x()
/// returns AuditResult, the ID/group/layer fields are duplicated as string literals
// ── --audit-profile tests ─────────────────────────────────────────

#[test]
fn test_audit_profile_rejects_unknown_value() {
    // clap's value_enum rejects unknown values with exit code 2 — no
    // custom validation needed.
    self_audit(&["audit", ".", "--audit-profile", "not-a-real-category"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("audit-profile"));
}

#[test]
fn test_audit_profile_echoed_in_json_output() {
    let assert = self_audit(&[
        "audit",
        ".",
        "--audit-profile",
        "human-tui",
        "--output",
        "json",
    ])
    .assert();
    // Non-zero exit OK — anc has warnings on itself; we're asserting the
    // scorecard shape, not the pass/fail verdict.
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");
    assert_eq!(parsed["audit_profile"], "human-tui");
    assert_eq!(parsed["schema_version"], "0.10");
}

#[test]
fn test_audit_profile_suppresses_listed_audits() {
    let assert = self_audit(&[
        "audit",
        ".",
        "--audit-profile",
        "human-tui",
        "--output",
        "json",
    ])
    .assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");

    // Suppressed audits appear in results[] with Skip + structured evidence
    // so readers see what was excluded.
    let results = parsed["results"].as_array().expect("results is array");
    let suppressed: Vec<&serde_json::Value> = results
        .iter()
        .filter(|r| {
            r["evidence"]
                .as_str()
                .is_some_and(|s| s.contains("suppressed by audit_profile: human-tui"))
        })
        .collect();

    assert!(
        !suppressed.is_empty(),
        "expected at least one audit suppressed by human-tui profile, got results: {results:?}",
    );
    // Every suppressed result must be status=skip, not a fresh verdict.
    for r in &suppressed {
        assert_eq!(r["status"], "skip", "suppressed audit must be status=skip");
    }
}

#[test]
fn test_audit_profile_absent_emits_null() {
    // No --audit-profile flag: scorecard should echo null, preserving
    // v0.1.2 behavior for consumers that feature-detect.
    let assert = self_audit(&["audit", ".", "--output", "json"]).assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");
    assert!(parsed["audit_profile"].is_null());
}

#[test]
fn test_audit_profile_shrinks_audience_denominator() {
    // When --audit-profile human-tui suppresses p1-non-interactive (one
    // of the 4 audience signal audits), the classifier can't form a 4-way
    // verdict. Expect audience: null per R2.
    let assert = self_audit(&[
        "audit",
        ".",
        "--audit-profile",
        "human-tui",
        "--output",
        "json",
    ])
    .assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");
    assert!(
        parsed["audience"].is_null(),
        "audience should be null when a signal audit is suppressed (got {:?})",
        parsed["audience"],
    );
}

#[test]
fn test_audience_non_null_on_self_dogfood() {
    // End-to-end guard for the main.rs → scorecard audience handoff.
    // A unit test in `src/scorecard` feeds synthetic `AuditResult`s into
    // `classify()`, but only an integration run exercises
    // `run_audit()` → `classify()` → `build_scorecard()` on real data.
    // A regression that passes `None` at the main.rs call site would pass
    // every existing unit test and only fail here.
    //
    // Self-dogfood produces `agent-optimized` today — but the specific
    // label isn't the contract. What matters is that `audience` is a
    // non-null string (classifier actually ran) and that `audience_reason`
    // is absent (no gap to explain).
    let assert = self_audit(&["audit", ".", "--output", "json"]).assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");

    let audience = parsed["audience"].as_str().unwrap_or_else(|| {
        panic!(
            "self-dogfood must produce a concrete audience label, got {:?}",
            parsed["audience"]
        )
    });
    assert!(
        matches!(audience, "agent-optimized" | "mixed" | "human-primary"),
        "audience must be one of the 3 enum values, got {audience:?}",
    );
    assert!(
        parsed.get("audience_reason").is_none(),
        "audience_reason key should be absent when audience is labeled, got {}",
        parsed["audience_reason"],
    );
}

#[test]
fn test_principle_filter_forces_audience_null() {
    // `--principle 2` drops every non-P2 audit from `all_audits` before
    // the run loop. Since the 4 audience signals span P1, P2, P6, P7,
    // three of them disappear — audience must be null with
    // `audience_reason: "insufficient_signal"`.
    let assert = self_audit(&["audit", ".", "--principle", "2", "--output", "json"]).assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");

    assert!(
        parsed["audience"].is_null(),
        "filtering to a single principle drops 3 of 4 signal audits — audience must be null",
    );
    assert_eq!(parsed["audience_reason"], "insufficient_signal");
}

#[test]
fn test_scorecard_json_has_stable_top_level_keys() {
    // Snapshot-style contract check: the site renderer and any agent
    // consumer pin against this exact key set. A regression that
    // accidentally renames or drops a top-level key fails here rather
    // than silently breaking downstream consumption. New keys (always
    // additive) should add to EXPECTED; removals or renames require a
    // plan revision because they break consumers built against earlier
    // 0.x revisions.
    //
    // Enforcing "no unexpected keys" too (bidirectional check) means an
    // accidental extra key also fails — which is the correct behavior
    // for a versioned schema contract.
    let assert = self_audit(&["audit", ".", "--output", "json"]).assert();
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");
    let obj = parsed.as_object().expect("scorecard is a JSON object");

    const EXPECTED: &[&str] = &[
        "schema_version",
        "results",
        "summary",
        "coverage_summary",
        "audience",
        "audit_profile",
        "spec_version",
        // 0.4 additions — see docs/plans/2026-04-29-001-feat-scorecard-schema-metadata-plan.md.
        "tool",
        "anc",
        "run",
        "target",
        // 0.5 addition — agent-native badge block (eligibility, embed
        // snippet, scorecard/badge URLs).
        "badge",
    ];
    // `audience_reason` is present only when audience is null — on the
    // self-dogfood it should NOT appear, consistent with the skip rule.
    const OPTIONAL: &[&str] = &["audience_reason"];

    for key in EXPECTED {
        assert!(
            obj.contains_key(*key),
            "scorecard JSON missing required key {key:?}; got {:?}",
            obj.keys().collect::<Vec<_>>(),
        );
    }
    let unexpected: Vec<&String> = obj
        .keys()
        .filter(|k| !EXPECTED.contains(&k.as_str()) && !OPTIONAL.contains(&k.as_str()))
        .collect();
    assert!(
        unexpected.is_empty(),
        "scorecard JSON grew unexpected top-level key(s): {unexpected:?}. Additive? \
         Add to EXPECTED/OPTIONAL in this test. Breaking? Plan revision required.",
    );

    // Fixed enumerations also pin against the renderer contract.
    assert_eq!(obj["schema_version"], "0.10");
}

#[test]
fn test_audit_profile_diagnostic_does_not_panic_on_self() {
    // Dogfood edge case from the plan: `diagnostic-only` suppresses
    // p5-dry-run on the self-target. Schema 0.6 emits one result per
    // requirement-row, so the suppressed probe surfaces under its row id
    // `p5-must-dry-run` (covered by the `p5-dry-run` audit) with
    // `audit_id: "p5-dry-run"` for provenance.
    let assert = self_audit(&[
        "audit",
        ".",
        "--audit-profile",
        "diagnostic-only",
        "--output",
        "json",
    ])
    .assert()
    .code(predicate::in_iter([0, 1, 2]));
    let output = assert.get_output().stdout.clone();
    let json_str = String::from_utf8(output).expect("utf8 stdout");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");

    let results = parsed["results"].as_array().expect("results is array");
    let p5 = results
        .iter()
        .find(|r| r["id"] == "p5-must-dry-run" && r["audit_id"] == "p5-dry-run")
        .expect("p5-must-dry-run row (from p5-dry-run probe) should appear in results[]");
    assert_eq!(
        p5["status"], "skip",
        "diagnostic-only must suppress p5-dry-run to Skip (got {p5})",
    );
    let evidence = p5["evidence"]
        .as_str()
        .expect("suppressed p5-must-dry-run carries evidence string");
    assert!(
        evidence.contains("suppressed by audit_profile: diagnostic-only"),
        "expected suppression evidence prefix, got {evidence:?}",
    );
    assert_eq!(parsed["audit_profile"], "diagnostic-only");
}

/// instead of derived from self.id()/self.group()/self.layer(). This test walks the
/// source to catch regressions. Pure Rust — no external tooling required.
#[test]
fn convention_audit_x_returns_audit_status_not_audit_result() {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/audits/source");
    assert!(
        root.is_dir(),
        "source audits dir not found: {}",
        root.display()
    );

    let mut violations: Vec<String> = Vec::new();
    visit_dir(&root, &mut |path, contents| {
        // Match `fn audit_<anything>(...) -> AuditResult` allowing any visibility
        // modifier and either single-line or multi-line signatures.
        // We search for `fn audit_` then look ahead for `-> AuditResult` before the
        // next `{` (end of signature).
        for (i, line) in contents.lines().enumerate() {
            if let Some(idx) = line.find("fn audit_") {
                // Collect signature text until we hit `{` (end of signature)
                let mut sig = String::new();
                let rest = &line[idx..];
                sig.push_str(rest);
                if !sig.contains('{') {
                    // signature continues on following lines
                    for cont in contents.lines().skip(i + 1) {
                        sig.push(' ');
                        sig.push_str(cont);
                        if cont.contains('{') {
                            break;
                        }
                    }
                }
                let sig_end = sig.find('{').map(|e| &sig[..e]).unwrap_or(&sig);
                if sig_end.contains("-> AuditResult") {
                    violations.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
    });

    assert!(
        violations.is_empty(),
        "Found {} audit_x() function(s) returning AuditResult instead of AuditStatus. \
         See CLAUDE.md 'Source Audit Convention' — audit_x() must return AuditStatus \
         so run() can use self.id()/self.group()/self.layer() as the sole source of truth.\n\n\
         Violations:\n{}",
        violations.len(),
        violations.join("\n")
    );

    fn visit_dir<F: FnMut(&Path, &str)>(dir: &Path, f: &mut F) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            if path.is_dir() {
                visit_dir(&path, f);
            } else if path.extension() == Some(OsStr::new("rs")) {
                let contents = fs::read_to_string(&path).expect("read_to_string");
                f(&path, &contents);
            }
        }
    }
}

/// CLAUDE.md "Source Audit Convention" says: **no `Audit` impl constructs
/// `AuditResult` outside its own `run()`.** Every audit file's
/// `AuditResult { ... }` struct literal must sit inside a `fn run(`
/// function body — not in helpers, module-level code, or anything else.
///
/// The runtime layer (`src/main.rs`) is exempt — it legitimately
/// constructs `AuditResult` in the error and audit_profile-suppression
/// branches using `audit.id()` / `audit.label()` / `audit.group()` /
/// `audit.layer()` from the trait, not string literals. Test doubles
/// inside `#[cfg(test)]` are also exempt.
///
/// This test walks every `src/audits/**/*.rs` file, strips the
/// `#[cfg(test)]` section, and flags any `AuditResult {` literal whose
/// nearest preceding `fn <name>(` declaration is not named `run`. Paired
/// with `convention_audit_x_returns_audit_status_not_audit_result`
/// above (which catches helpers returning AuditResult), this enforces
/// the full convention.
#[test]
fn convention_audit_result_constructed_only_in_run_body() {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/audits");
    assert!(
        root.is_dir(),
        "audits root dir not found: {}",
        root.display()
    );

    let mut violations: Vec<String> = Vec::new();
    visit_dir_all(&root, &mut |path, contents| {
        // Strip everything at and below the first `#[cfg(test)]` — test
        // modules construct AuditResult via FakeAudit / make_result and
        // are legitimately exempt from the convention.
        let scan = match contents.find("#[cfg(test)]") {
            Some(cut) => &contents[..cut],
            None => contents,
        };

        let lines: Vec<&str> = scan.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            // Match struct-literal construction, not the return-type
            // position in a function signature (`-> AuditResult {`).
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            let idx = match line.find("AuditResult {") {
                Some(k) => k,
                None => continue,
            };
            // Skip the signature return-type case.
            let before = &line[..idx];
            if before.trim_end().ends_with("->") {
                continue;
            }

            // Walk backward to find the nearest `fn <name>(` declaration.
            let enclosing_fn = lines[..i]
                .iter()
                .rev()
                .find_map(|l| {
                    let t = l.trim_start();
                    // Ignore comment lines mentioning `fn foo(`.
                    if t.starts_with("//") {
                        return None;
                    }
                    let pos = t.find("fn ")?;
                    let after = &t[pos + 3..];
                    let name_end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
                    Some(after[..name_end].to_string())
                })
                .unwrap_or_else(|| "<module>".to_string());

            if enclosing_fn != "run" {
                violations.push(format!(
                    "{}:{}: AuditResult constructed inside `fn {enclosing_fn}`, not `fn run`",
                    path.display(),
                    i + 1,
                ));
            }
        }
    });

    assert!(
        violations.is_empty(),
        "Found {} AuditResult construction(s) outside `fn run` in src/audits/. \
         CLAUDE.md 'Source Audit Convention' requires run() to be the sole \
         AuditResult constructor per Audit impl. Move the construction into \
         run() (helpers should return AuditStatus).\n\n\
         Violations:\n{}",
        violations.len(),
        violations.join("\n")
    );

    fn visit_dir_all<F: FnMut(&Path, &str)>(dir: &Path, f: &mut F) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            if path.is_dir() {
                visit_dir_all(&path, f);
            } else if path.extension() == Some(OsStr::new("rs")) {
                let contents = fs::read_to_string(&path).expect("read_to_string");
                f(&path, &contents);
            }
        }
    }
}

// ── JSON envelope intercept (p2-must-json-errors) ─────────────────

/// Bad invocation under `--output json` MUST emit a JSON envelope whose
/// fields fill the three roles `p2-must-json-errors` names: an error class, a
/// machine-matchable code, and a human message (here `error`, `kind`, and
/// `message`). Without this, agents that pinned to JSON can't recover failure
/// mode without a separate text parser.
#[test]
fn test_bad_invocation_emits_json_error_envelope() {
    let assert = cmd()
        .args(["--this-flag-does-not-exist-anc", "--output", "json"])
        .assert()
        .code(2);

    let stderr = String::from_utf8(assert.get_output().stderr.clone()).expect("utf8 stderr");
    let line = stderr
        .lines()
        .next()
        .expect("envelope should be on the first stderr line");
    let parsed: serde_json::Value =
        serde_json::from_str(line).expect("first stderr line should parse as JSON");
    let obj = parsed.as_object().expect("envelope is a JSON object");
    assert!(obj.contains_key("error"));
    assert!(obj.contains_key("kind"));
    assert!(obj.contains_key("message"));
    assert_eq!(obj["exit_code"], 2);
}

/// Top-level `--json` alias must trigger the same JSON envelope contract.
#[test]
fn test_bad_invocation_with_json_alias_emits_envelope() {
    let assert = cmd()
        .args(["--json", "--this-flag-does-not-exist-anc"])
        .assert()
        .code(2);

    let stderr = String::from_utf8(assert.get_output().stderr.clone()).expect("utf8 stderr");
    let line = stderr.lines().next().expect("envelope on first line");
    let parsed: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
    let obj = parsed.as_object().expect("object");
    assert_eq!(obj["kind"], "usage");
}

/// `--help --output json` must emit a JSON envelope wrapping the help text.
/// Tests the success-envelope arm of `p2-should-consistent-envelope`.
#[test]
fn test_help_under_json_mode_emits_json_envelope() {
    let assert = cmd().args(["--help", "--output", "json"]).assert().code(0);
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8 stdout");
    let line = stdout
        .lines()
        .next()
        .expect("help envelope on first stdout line");
    let parsed: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
    let obj = parsed.as_object().expect("object");
    assert_eq!(obj["kind"], "help");
    assert!(obj["data"].is_string());
}

/// `--version --output json` must emit a JSON envelope with name + version.
#[test]
fn test_version_under_json_mode_emits_json_envelope() {
    let assert = cmd()
        .args(["--version", "--output", "json"])
        .assert()
        .code(0);
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8 stdout");
    let line = stdout
        .lines()
        .next()
        .expect("version envelope on first stdout line");
    let parsed: serde_json::Value = serde_json::from_str(line).expect("valid JSON");
    let obj = parsed.as_object().expect("object");
    assert_eq!(obj["kind"], "version");
    assert_eq!(obj["data"]["name"], "anc");
    assert!(obj["data"]["version"].is_string());
}

/// Text mode (no JSON flag) must still produce clap's default rendering for
/// bad invocations — confirms the envelope path is gated on JSON mode.
#[test]
fn test_bad_invocation_without_json_uses_clap_rendering() {
    let assert = cmd()
        .args(["--this-flag-does-not-exist-anc"])
        .assert()
        .code(2);
    let stderr = String::from_utf8(assert.get_output().stderr.clone()).expect("utf8 stderr");
    assert!(
        stderr.contains("error:"),
        "expected clap text error rendering, got: {stderr}"
    );
    // Ensure the first line is NOT JSON — proves we didn't accidentally
    // route text-mode errors through the envelope.
    let first = stderr.lines().next().unwrap_or("");
    assert!(
        serde_json::from_str::<serde_json::Value>(first).is_err(),
        "text-mode error must not be JSON, but first line parsed: {first}"
    );
}

// ── next_step on every JSON error envelope ─────────────────────────

const CLI_REFERENCE_DOCS: &str = "https://github.com/brettdavies/agentnative-cli#cli-reference";

/// The first stderr line of a failing `--output json` invocation, parsed.
fn error_envelope(args: &[&str]) -> serde_json::Value {
    error_envelope_of(cmd().args(args))
}

/// The JSON error envelope `anc` prints on stderr, once it exits 2.
fn error_envelope_of(anc: &mut Command) -> serde_json::Value {
    let output = anc.output().expect("spawn anc");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    let line = stderr.lines().next().expect("envelope on the first line");
    serde_json::from_str(line).unwrap_or_else(|e| panic!("not JSON ({e}): {line}"))
}

#[test]
fn a_parse_error_envelope_points_at_the_subcommands_help() {
    let envelope = error_envelope(&["audit", "--no-such-flag", "--output", "json"]);
    assert_eq!(envelope["error"], "unknown-argument", "{envelope}");
    assert_eq!(envelope["argument"], "--no-such-flag", "{envelope}");
    assert_eq!(
        envelope["next_step"],
        serde_json::json!({
            "action": "show-help",
            "command": "anc audit --help",
            "docs": CLI_REFERENCE_DOCS,
        }),
        "{envelope}"
    );
}

#[test]
fn an_invalid_value_envelope_echoes_the_value() {
    let envelope = error_envelope(&["skill", "install", "nohost", "--output", "json"]);
    assert_eq!(envelope["error"], "invalid-value", "{envelope}");
    assert_eq!(envelope["value"], "nohost", "{envelope}");
    assert_eq!(
        envelope["next_step"]["command"], "anc skill install --help",
        "{envelope}"
    );
}

#[test]
fn a_missing_subcommand_envelope_points_at_the_top_level_help() {
    let envelope = error_envelope(&["--json"]);
    assert_eq!(envelope["error"], "missing-subcommand", "{envelope}");
    assert_eq!(
        envelope["next_step"],
        serde_json::json!({
            "action": "show-help",
            "command": "anc --help",
            "docs": CLI_REFERENCE_DOCS,
        }),
        "{envelope}"
    );
}

#[test]
#[cfg(unix)]
fn a_runtime_error_envelope_points_at_the_subcommands_help() {
    // With no `which` on PATH, `--command` cannot be resolved at all: a
    // runtime error, not one of the unusable-target reasons. Windows finds
    // `where` in System32 whatever PATH holds.
    let empty = tempfile::tempdir().expect("tempdir");
    let envelope = error_envelope_of(cmd().env("PATH", empty.path()).args([
        "audit",
        "--command",
        "ls",
        "--output",
        "json",
    ]));
    assert_eq!(envelope["error"], "app-error", "{envelope}");
    assert_eq!(envelope["kind"], "runtime", "{envelope}");
    assert_eq!(
        envelope["next_step"],
        serde_json::json!({
            "action": "show-help",
            "command": "anc audit --help",
            "docs": CLI_REFERENCE_DOCS,
        }),
        "{envelope}"
    );
}

// ── argument validation ────────────────────────────────────────────

#[test]
fn a_principle_outside_one_to_eight_is_a_usage_error() {
    for bad in ["0", "9"] {
        let output = cmd()
            .args(["audit", "--command", "ls", "--principle", bad])
            .output()
            .expect("spawn anc");
        assert_eq!(
            output.status.code(),
            Some(2),
            "--principle {bad}: {output:?}"
        );
        assert!(
            output.stdout.is_empty(),
            "no scorecard for --principle {bad}"
        );
        let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
        assert!(stderr.contains("1..=8"), "names the valid range: {stderr}");
    }
    let envelope = error_envelope(&[
        "audit",
        "--command",
        "ls",
        "--principle",
        "9",
        "--output",
        "json",
    ]);
    assert_eq!(envelope["error"], "value-validation", "{envelope}");
    assert_eq!(envelope["value"], "9", "{envelope}");
}

/// A Rust crate with one source file, for source-only runs whose output
/// depends only on the flags.
fn tiny_crate() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        tmp.path().join("Cargo.toml"),
        "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write Cargo.toml");
    std::fs::create_dir_all(tmp.path().join("src")).expect("mkdir src");
    std::fs::write(tmp.path().join("src/main.rs"), "fn main() {}\n").expect("write main.rs");
    tmp
}

fn source_audit(
    dir: &std::path::Path,
    env: &[(&str, &str)],
    args: &[&str],
) -> std::process::Output {
    let mut command = cmd();
    for (key, value) in env {
        command.env(key, value);
    }
    command
        .args(["audit", dir.to_str().expect("utf-8 path"), "--source"])
        .args(args)
        .output()
        .expect("spawn anc")
}

#[test]
fn an_explicit_verbose_overrides_a_quiet_environment_but_not_a_quiet_flag() {
    let tmp = tiny_crate();
    let verbose = source_audit(tmp.path(), &[], &["--verbose"]);
    let over_env = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", "1")], &["--verbose"]);
    assert_eq!(
        over_env.status.code(),
        verbose.status.code(),
        "{over_env:?}"
    );
    assert_eq!(over_env.stdout, verbose.stdout, "--verbose beats the env");

    let both = source_audit(tmp.path(), &[], &["-q", "--verbose"]);
    assert_eq!(both.status.code(), Some(2), "{both:?}");
    let stderr = String::from_utf8_lossy(&both.stderr);
    assert!(stderr.contains("cannot be used with"), "{stderr}");

    let quiet = source_audit(tmp.path(), &[], &["-q"]);
    let over_verbose = source_audit(tmp.path(), &[("AGENTNATIVE_VERBOSE", "1")], &["-q"]);
    assert_eq!(
        over_verbose.status.code(),
        quiet.status.code(),
        "{over_verbose:?}"
    );
    assert_eq!(over_verbose.stdout, quiet.stdout, "--quiet beats the env");

    let quiet_env_only = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", "1")], &[]);
    assert_eq!(
        quiet_env_only.stdout, quiet.stdout,
        "the env still means -q"
    );
}

#[test]
fn agentnative_quiet_accepts_one_and_zero() {
    let tmp = tiny_crate();
    let quiet = source_audit(tmp.path(), &[], &["-q"]);
    let loud = source_audit(tmp.path(), &[], &[]);
    assert_ne!(quiet.stdout, loud.stdout, "-q changes the output");

    let one = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", "1")], &[]);
    assert!(
        !String::from_utf8_lossy(&one.stderr).contains("invalid value"),
        "AGENTNATIVE_QUIET=1 parses: {one:?}"
    );
    assert_eq!(one.stdout, quiet.stdout, "AGENTNATIVE_QUIET=1 is -q");

    let zero = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", "0")], &[]);
    assert!(
        !String::from_utf8_lossy(&zero.stderr).contains("invalid value"),
        "AGENTNATIVE_QUIET=0 parses: {zero:?}"
    );
    assert_eq!(zero.stdout, loud.stdout, "AGENTNATIVE_QUIET=0 is no -q");
}

#[test]
fn agentnative_verbose_accepts_one_and_zero() {
    let tmp = tiny_crate();
    let one = source_audit(tmp.path(), &[("AGENTNATIVE_VERBOSE", "1")], &[]);
    let stderr = String::from_utf8_lossy(&one.stderr);
    assert!(
        stderr.contains("verbose: anc"),
        "AGENTNATIVE_VERBOSE=1 is -v: {stderr}"
    );

    let zero = source_audit(tmp.path(), &[("AGENTNATIVE_VERBOSE", "0")], &[]);
    assert!(
        !String::from_utf8_lossy(&zero.stderr).contains("invalid value"),
        "AGENTNATIVE_VERBOSE=0 parses: {zero:?}"
    );
    let stderr = String::from_utf8_lossy(&zero.stderr);
    assert!(
        !stderr.contains("verbose: anc"),
        "AGENTNATIVE_VERBOSE=0 is no -v: {stderr}"
    );
}

#[test]
fn a_boolean_env_var_is_on_for_any_value_but_a_falsey_one() {
    let tmp = tiny_crate();
    let quiet = source_audit(tmp.path(), &[], &["-q"]);
    let loud = source_audit(tmp.path(), &[], &[]);
    for on in ["yes", "maybe", "TRUE"] {
        let output = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", on)], &[]);
        assert_eq!(output.stdout, quiet.stdout, "AGENTNATIVE_QUIET={on} is -q");
    }
    for off in ["", "no", "OFF", "false"] {
        let output = source_audit(tmp.path(), &[("AGENTNATIVE_QUIET", off)], &[]);
        assert_eq!(
            output.stdout, loud.stdout,
            "AGENTNATIVE_QUIET={off:?} is no -q"
        );
    }
}

// ── Routing guard for the web verb ────────────────────────────────
//
// `anc <token>` chose between `audit` and nothing before the web verb
// existed; it now chooses between `audit` and `web`. These pin both
// halves: every form that routed to audit before still does, and only a
// token that reads as a network target reaches the new verb.

/// Every bare form the argv suite documents still resolves to `audit`.
/// The observable is the audit path's own offline error for a missing
/// target, which a web run could never produce.
#[test]
fn test_previously_valid_bare_forms_still_route_to_audit() {
    // A name that would satisfy the web grammar if it were not a path.
    let audit_forms: &[&[&str]] = &[
        &["anc-web-audit-missing"],
        &["anc-web-audit-missing.json"],
        &["anc-web-audit-missing.toml"],
        &["./anc-web-audit-missing.dev"],
        &["../anc-web-audit-missing.dev"],
        &["/anc-web-audit-missing.dev"],
        &["-q", "anc-web-audit-missing"],
        &["--verbose", "anc-web-audit-missing"],
        &["--", "anc-web-audit-missing"],
    ];
    for form in audit_forms {
        let assert = cmd().args(*form).assert().code(2);
        let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
        assert!(
            stderr.contains("path does not exist"),
            "{form:?} must stay on the audit path, got: {stderr}"
        );
    }
}

/// The dogfood run still completes, and `anc .` still agrees with
/// `anc audit .` now that a second verb can claim the first argument.
#[test]
fn test_dogfood_and_implicit_audit_survive_the_web_verb() {
    let implicit = self_audit(&[".", "--output", "json"]);
    let explicit = self_audit(&["audit", ".", "--output", "json"]);
    assert_eq!(implicit.status.code(), explicit.status.code());
    let implicit_json: serde_json::Value =
        serde_json::from_slice(&implicit.stdout).expect("implicit JSON");
    let explicit_json: serde_json::Value =
        serde_json::from_slice(&explicit.stdout).expect("explicit JSON");
    assert_eq!(implicit_json["summary"], explicit_json["summary"]);
    // The audit scorecard, not the web one: the two schema families are
    // distinguishable by their own keys.
    assert!(implicit_json.get("results").is_some());
    assert!(implicit_json.get("coverage_summary").is_some());
    assert!(
        implicit_json.get("mcp_discovery").is_none(),
        "the audit verb must not emit a web scorecard"
    );
}

/// Bare `anc` still prints help and exits 2 rather than auditing or
/// probing anything, which is the fork-bomb guard the dogfood depends on.
#[cfg(feature = "web")]
#[test]
fn test_bare_invocation_still_guards_against_self_spawn() {
    cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Usage"));
    // The help text offers both verbs, so the guard is discoverable.
    let help = cmd().args(["--help"]).assert().code(0);
    let stdout = String::from_utf8_lossy(&help.get_output().stdout).into_owned();
    assert!(stdout.contains("audit"), "{stdout}");
    assert!(stdout.contains("web"), "{stdout}");
}

/// The one exit-code table, across both verbs (KTD12). `anc audit` and
/// `anc web` return the same four codes for the same kinds of outcome, and
/// this pins every code the binary can return from a real invocation so a
/// later edit cannot quietly merge two cases into one.
#[cfg(feature = "web")]
#[test]
fn test_exit_code_table_holds_across_both_verbs() {
    // 2: a usage error, on either verb.
    cmd().assert().code(2);
    cmd()
        .args(["--this-flag-does-not-exist-anc"])
        .assert()
        .code(2);
    cmd()
        .args(["web", "127.0.0.1:9", "--check", "no-such-check-id"])
        .assert()
        .code(2);

    // 3: could not check, here because the web target never answers. `anc
    // audit` returns it too, when an audit errored or none applied.
    cmd().args(["web", "127.0.0.1:9"]).assert().code(3);

    // 0, 1 or 2 from a real audit: the verdict codes. The dogfood run is
    // whichever its own scorecard earns, and every value is in the table.
    let audit = self_audit(&["audit", "."]).assert();
    let code = audit.get_output().status.code().expect("an exit code");
    assert!(
        (0..=2).contains(&code),
        "`anc audit .` returned {code}; a self-audit reaches a verdict, 0, 1 or 2"
    );

    // The table is published in one place and every run names its code.
    let help = cmd().args(["web", "--help"]).assert().code(0);
    let text = String::from_utf8_lossy(&help.get_output().stdout).into_owned();
    for row in [
        "0  clean",
        "1  warnings only",
        "2  failures present",
        "3  could not check",
    ] {
        assert!(text.contains(row), "`anc web --help` lost `{row}`");
    }
}

// ── Inherited environment ──────────────────────────────────────────

/// A token exported for `anc web` stays with anc: the binary an audit
/// spawns, which could be anyone's, starts without it.
#[test]
#[cfg(unix)]
fn an_audited_binary_never_inherits_the_web_token() {
    let dump = tempfile::NamedTempFile::new().expect("temp file");
    cmd()
        .args([
            "audit",
            &fixture_path("env-dump/probe.sh"),
            "--output",
            "json",
        ])
        .env("ANC_WEB_TOKEN", "fixture-token-must-not-leak")
        .env("ANC_WEB_TOKEN_HOST", "fixture-host-must-not-leak")
        .env("ANC_TEST_ENV_DUMP", dump.path())
        .output()
        .expect("anc runs");
    let seen = std::fs::read_to_string(dump.path()).expect("the fixture's dump");
    assert!(
        seen.contains("ANC_TEST_ENV_DUMP="),
        "the fixture never ran: {seen:?}"
    );
    assert!(
        !seen.contains("ANC_WEB_TOKEN")
            && !seen.contains("fixture-token-must-not-leak")
            && !seen.contains("fixture-host-must-not-leak"),
        "an audited binary inherited the web token or its host:\n{seen}"
    );
}

/// A probe never reaches a display, so a GUI app run as `tool -V` cannot
/// open a window, even on a headless X server the operator's shell exports.
#[test]
#[cfg(unix)]
fn an_audited_binary_never_inherits_a_display() {
    let dump = tempfile::NamedTempFile::new().expect("temp file");
    cmd()
        .args([
            "audit",
            &fixture_path("env-dump/probe.sh"),
            "--output",
            "json",
        ])
        .env("DISPLAY", ":99")
        .env("WAYLAND_DISPLAY", "wayland-99")
        .env("XAUTHORITY", "/fixture/.Xauthority")
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/fixture/bus")
        .env("ANC_TEST_ENV_DUMP", dump.path())
        .output()
        .expect("anc runs");
    let seen = std::fs::read_to_string(dump.path()).expect("the fixture's dump");
    assert!(
        seen.contains("ANC_TEST_ENV_DUMP="),
        "the fixture never ran: {seen:?}"
    );
    let operators = [
        "DISPLAY=:99",
        "WAYLAND_DISPLAY=wayland-99",
        "XAUTHORITY=/fixture/.Xauthority",
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/fixture/bus",
    ];
    let leaked: Vec<&str> = seen
        .lines()
        .filter(|line| {
            operators.contains(line)
                || line.starts_with("DISPLAY=")
                || line.starts_with("XAUTHORITY=")
        })
        .collect();
    assert!(
        leaked.is_empty(),
        "an audited binary inherited a display: {leaked:?}"
    );
    // Unset, a Wayland or D-Bus client connects to the default socket in
    // $XDG_RUNTIME_DIR, so both point at an address nothing listens on.
    for unreachable in [
        "WAYLAND_DISPLAY=/dev/null",
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null",
    ] {
        assert!(
            seen.lines().any(|line| line == unreachable),
            "an audited binary was not given {unreachable}:\n{seen}"
        );
    }
}

// ── Probe lifetime ─────────────────────────────────────────────────

/// The pids the `probe-leftovers` fixture appended to `file`.
#[cfg(unix)]
fn recorded_pids(file: &std::path::Path) -> Vec<libc::pid_t> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// Of `pids`, the processes still alive once a killed one has had time to
/// be reaped. Each survivor is then killed, so a failing test leaves nothing
/// behind.
#[cfg(unix)]
fn survivors(pids: &[libc::pid_t]) -> Vec<libc::pid_t> {
    use std::time::{Duration, Instant};

    // SAFETY: signal 0 only checks that the process exists.
    let is_alive = |pid: libc::pid_t| unsafe { libc::kill(pid, 0) == 0 };
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut alive = pids.to_vec();
    alive.retain(|&pid| is_alive(pid));
    while !alive.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        alive.retain(|&pid| is_alive(pid));
    }
    for &pid in &alive {
        // SAFETY: kill only sends a signal.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    alive
}

/// Start `anc audit` on a fixture whose every probe hangs, with each signal
/// in `ignored` set to be ignored, as `nohup` sets SIGHUP, and `env` added to
/// anc's environment, and return once a probe is running.
#[cfg(unix)]
fn audit_until_a_probe_runs(
    pids: &std::path::Path,
    ignored: &'static [libc::c_int],
    env: &[(&str, &str)],
) -> std::process::Child {
    use std::os::unix::process::CommandExt;
    use std::time::{Duration, Instant};

    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_anc"));
    command
        .args([
            "audit",
            &fixture_path("probe-leftovers/probe.sh"),
            "--output",
            "json",
        ])
        .env("AGENTNATIVE_HOME_CONFIG", common::empty_home_config())
        .env("ANC_TEST_PID_FILE", pids)
        .env("ANC_TEST_PROBE_HANG", "1")
        .envs(env.iter().copied())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: the closure runs between fork and exec and calls only signal,
    // which is async-signal-safe.
    unsafe {
        command.pre_exec(move || {
            for &signal in ignored {
                libc::signal(signal, libc::SIG_IGN);
            }
            Ok(())
        });
    }
    let anc = command.spawn().expect("anc starts");
    let deadline = Instant::now() + Duration::from_secs(10);
    while recorded_pids(pids).len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    anc
}

/// Interrupting anc while a probe runs ends the probe and what it started,
/// not only anc, and anc still dies by the signal it was sent.
#[test]
#[cfg(unix)]
fn interrupting_an_audit_ends_the_probe_it_was_running() {
    use std::os::unix::process::ExitStatusExt;

    let pids = tempfile::NamedTempFile::new().expect("temp file");
    let mut anc = audit_until_a_probe_runs(pids.path(), &[], &[]);
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(anc.id() as libc::pid_t, libc::SIGINT) };
    let status = anc.wait().expect("anc exits");

    let started = recorded_pids(pids.path());
    let survivors = survivors(&started);
    assert!(!started.is_empty(), "no probe ran before the deadline");
    assert_eq!(
        status.signal(),
        Some(libc::SIGINT),
        "anc exited with {status:?}"
    );
    assert!(
        survivors.is_empty(),
        "these probe processes outlived the interrupted audit: {survivors:?}"
    );
}

/// A signal anc was started ignoring stays ignored, and the others still
/// end the running probe.
#[test]
#[cfg(unix)]
fn a_signal_anc_was_started_ignoring_stays_ignored() {
    use std::os::unix::process::ExitStatusExt;
    use std::time::Duration;

    let pids = tempfile::NamedTempFile::new().expect("temp file");
    let mut anc = audit_until_a_probe_runs(pids.path(), &[libc::SIGINT], &[]);
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(anc.id() as libc::pid_t, libc::SIGINT) };
    std::thread::sleep(Duration::from_millis(300));
    let after_interrupt = anc.try_wait().expect("anc's status");
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(anc.id() as libc::pid_t, libc::SIGTERM) };
    let status = anc.wait().expect("anc exits");

    let started = recorded_pids(pids.path());
    let survivors = survivors(&started);
    assert!(
        after_interrupt.is_none(),
        "an ignored SIGINT ended anc: {after_interrupt:?}"
    );
    assert_eq!(
        status.signal(),
        Some(libc::SIGTERM),
        "anc exited with {status:?}"
    );
    assert!(
        survivors.is_empty(),
        "these probe processes outlived the terminated audit: {survivors:?}"
    );
}

/// A SIGKILL to anc reaches no handler, so the running probe is set to die
/// with anc instead. What the probe started is not covered.
#[test]
#[cfg(target_os = "linux")]
fn killing_anc_ends_the_probe_it_was_running() {
    let pids = tempfile::NamedTempFile::new().expect("temp file");
    let mut anc = audit_until_a_probe_runs(pids.path(), &[], &[]);
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(anc.id() as libc::pid_t, libc::SIGKILL) };
    anc.wait().expect("anc exits");

    let started = recorded_pids(pids.path());
    let survivors = survivors(&started);
    let probe = *started.get(1).expect("the probe recorded its own pid");
    assert!(
        !survivors.contains(&probe),
        "the probe {probe} outlived anc"
    );
}

/// A signal that ends anc while a probe runs also ends what the probe moved
/// out of its process group, which anc adopted as the probe died.
#[test]
#[cfg(target_os = "linux")]
fn terminating_an_audit_ends_what_a_probe_moved_out_of_its_group() {
    use std::time::{Duration, Instant};

    let pids = tempfile::NamedTempFile::new().expect("temp file");
    let mut anc = audit_until_a_probe_runs(pids.path(), &[], &[("ANC_TEST_PROBE_SETSID", "1")]);
    let started = recorded_pids(pids.path());
    // The fixture records the leftover's pid when it forks it, before the
    // leftover calls `setsid`, and until then the group kill would end it.
    let left_its_group = || {
        // SAFETY: getpgid only reads another process's group.
        let pgid = unsafe { libc::getpgid(started[0]) };
        pgid > 0 && pgid != started[1]
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while started.len() == 2 && !left_its_group() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let escaped = started.len() == 2 && left_its_group();
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(anc.id() as libc::pid_t, libc::SIGTERM) };
    anc.wait().expect("anc exits");

    let survivors = survivors(&started);
    assert!(
        escaped,
        "the leftover never left the probe's group: {started:?}"
    );
    assert!(
        survivors.is_empty(),
        "these processes outlived the terminated audit: {survivors:?}"
    );
}

/// A process a probe moves out of its process group with `setsid`, as a
/// detached GUI app does, escapes the group kill. On Linux anc adopts it as
/// a child subreaper and ends it with the probe.
#[test]
#[cfg(target_os = "linux")]
fn an_audit_ends_what_a_probe_moved_out_of_its_group() {
    let pids = tempfile::NamedTempFile::new().expect("temp file");
    cmd()
        .args([
            "audit",
            &fixture_path("probe-leftovers/probe.sh"),
            "--output",
            "json",
        ])
        .env("ANC_TEST_PID_FILE", pids.path())
        .env("ANC_TEST_PROBE_SETSID", "1")
        .output()
        .expect("anc runs");
    let started = recorded_pids(pids.path());
    let survivors = survivors(&started);
    assert!(!started.is_empty(), "the fixture never ran");
    assert!(
        survivors.is_empty(),
        "these processes outlived the audit: {survivors:?}"
    );
}

/// Where anc is no child subreaper, as on macOS, nothing ends a process a
/// probe moves out of its group with `setsid`, so one left holding the
/// probe's output must not keep the audit waiting on that output.
#[test]
#[cfg(unix)]
fn a_leftover_holding_a_probes_output_does_not_hold_the_audit() {
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().expect("tempdir");
    let pids = dir.path().join("pids");
    let escaped = dir.path().join("escaped");
    let tool = dir.path().join("tool");
    // `setsid(1)` is Linux-only; perl's POSIX::setsid runs on macOS too. The
    // tool exits only once its child has left the group, so the probe's kill
    // can never reach the child before it detaches.
    let script = format!(
        "#!/bin/sh\n\
         perl -MPOSIX -e 'pipe(my $r, my $w) or die; my $pid = fork() // die; \
         if ($pid == 0) {{ close $r; POSIX::setsid() or die; \
         open(my $f, q{{>>}}, q{{{escaped}}}) or die; print $f \"$$ \", getpgrp(), \"\\n\"; close $f; \
         close $w; sleep 300; exit 0 }} \
         close $w; <$r>; open(my $p, q{{>>}}, q{{{pids}}}) or die; print $p \"$pid\\n\"; close $p;'\n\
         echo \"usage: tool [--help] [--version]\"\n",
        escaped = escaped.display(),
        pids = pids.display()
    );
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(&tool)
        .and_then(|mut f| std::io::Write::write_all(&mut f, script.as_bytes()))
        .expect("write the tool");

    let mut anc = std::process::Command::new(env!("CARGO_BIN_EXE_anc"))
        .args([
            "audit",
            tool.to_str().expect("utf-8 path"),
            "--output",
            "json",
        ])
        .env("AGENTNATIVE_HOME_CONFIG", common::empty_home_config())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("anc starts");
    let started = Instant::now();
    let bound = Duration::from_secs(30);
    let ended = loop {
        if anc.try_wait().expect("anc's status").is_some() {
            break true;
        }
        if started.elapsed() >= bound {
            let _ = anc.kill();
            let _ = anc.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let leftovers = recorded_pids(&pids);
    let groups: Vec<(i64, i64)> = std::fs::read_to_string(&escaped)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace().map(|t| t.parse::<i64>().ok());
            Some((it.next()??, it.next()??))
        })
        .collect();
    survivors(&leftovers);
    assert!(!leftovers.is_empty(), "the tool never ran");
    assert!(
        groups.len() == leftovers.len() && groups.iter().all(|(pid, pgrp)| pid == pgrp),
        "the leftover never left the probe's group: {groups:?}"
    );
    assert!(
        ended,
        "anc audit was still running after {bound:?}, held by a leftover with the probe's output"
    );
}
