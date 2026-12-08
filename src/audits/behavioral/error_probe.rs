//! Shared bad-invocation probe for the P2/P4 error-battery audits.
//!
//! Five behavioral audits share the same probe shape — run the binary with a
//! deliberately-bad flag, then inspect exit code / stderr / JSON envelope.
//! Centralizing the probe argument and the JSON-applicability gate keeps the
//! five audits consistent and means a future spec edit only touches one file.
//! Whether a tool has a JSON mode, and how to select it, comes from
//! [`json_mode`](crate::audits::behavioral::output_flags::json_mode): a flag
//! its help declares, or none for a tool whose bad-flag error is already a JSON
//! object.
//!
//! Probe choice rationale: an unknown long flag (`--this-flag-does-not-exist-anc`)
//! is universally rejected — clap exits 2, argparse exits 2, click exits 2,
//! cobra exits 1. Long form avoids `-x` collisions; the suffix names the
//! probe author so accidental matches against real flags are vanishingly rare.
//!
//! A probe of a subcommand ends in `--help`, because anc never calls a
//! subcommand without it: clap, cobra and click stop at the bad flag, and a
//! parser that ignores it or defers it (argparse) prints help instead of
//! running the subcommand.

use crate::audits::behavioral::output_flags::JsonMode;
use crate::runner::{BinaryRunner, RunResult, RunStatus};
use crate::types::AuditStatus;

/// The bad flag used by every error-battery probe.
pub(crate) const BAD_FLAG: &str = "--this-flag-does-not-exist-anc";

/// Run the binary with [`BAD_FLAG`]. Cached by the runner across audits, so
/// the five error-battery audits share a single child process.
pub(crate) fn probe_bad_invocation(runner: &BinaryRunner) -> RunResult {
    runner.run(&[BAD_FLAG], &[])
}

/// Why a JSON error audit has nothing to probe: the opening of its Skip
/// evidence.
pub(crate) const NO_JSON_MODE: &str = "no option definition in --help, or in the --help of a \
     top-level subcommand, declares a JSON mode (an output flag whose definition names json, or a \
     --json or --jsonl alias), and a bad flag's error is not a JSON object on stdout or stderr, \
     so the CLI's errors are not JSON by default";

/// Run the binary with the bad flag in JSON mode. Used by the JSON-specific
/// audits to see whether the CLI honors the JSON contract for error
/// reporting. `Err` holds the Skip for a subcommand that did not reject the
/// flag, whose error path a `--help` probe cannot reach.
pub(crate) fn probe_bad_invocation_json(
    runner: &BinaryRunner,
    mode: &JsonMode,
) -> Result<RunResult, AuditStatus> {
    let mut args = mode.args_with(&[BAD_FLAG]);
    if mode.subcommand.is_none() {
        return Ok(runner.run(&args, &[]));
    }
    args.push("--help");
    let result = runner.run(&args, &[]);
    if result.status == RunStatus::Ok && result.exit_code != Some(0) {
        return Ok(result);
    }
    Err(AuditStatus::Skip(format!(
        "`{}` answered --help rather than rejecting the flag, and anc calls a subcommand only \
         with --help, so its JSON error path could not be measured.",
        args.join(" ")
    )))
}

/// Run `--help` in JSON mode, the success-envelope baseline for
/// `p2-should-consistent-envelope`. `--help` is the only universally-safe
/// command to pair with a JSON mode without risking side effects.
pub(crate) fn probe_help_json(runner: &BinaryRunner, mode: &JsonMode) -> RunResult {
    runner.run(&mode.args_with(&["--help"]), &[])
}

/// Which stream carried a bad invocation's JSON error.
pub(crate) enum ErrorStream {
    /// stderr parses as JSON, the stream the requirements name.
    Stderr(serde_json::Value),
    /// Only stdout parses as JSON.
    Stdout,
    /// Neither stream parses as JSON.
    Neither,
}

fn parse_json(text: &str) -> Option<serde_json::Value> {
    serde_json::from_str(text.trim()).ok()
}

/// Read `result`'s streams for a JSON error, stderr first.
pub(crate) fn error_stream(result: &RunResult) -> ErrorStream {
    match (parse_json(&result.stderr), parse_json(&result.stdout)) {
        (Some(value), _) => ErrorStream::Stderr(value),
        (None, Some(_)) => ErrorStream::Stdout,
        (None, None) => ErrorStream::Neither,
    }
}

/// Whether the bad flag alone, with no flag selecting a mode, draws a JSON
/// error: a tool whose errors are JSON by default.
pub(crate) fn errors_are_json_by_default(runner: &BinaryRunner) -> bool {
    is_json_error(&probe_bad_invocation(runner))
}

/// Whether `result` is a probe that ran to completion, exited non-zero, and
/// printed a JSON object on stdout or stderr. An exit 0 is not an error, and
/// a crash or timeout leaves no answer to read.
fn is_json_error(result: &RunResult) -> bool {
    result.status == RunStatus::Ok
        && result.exit_code.is_some_and(|code| code != 0)
        && [&result.stderr, &result.stdout]
            .into_iter()
            .any(|text| parse_json(text).is_some_and(|value| value.is_object()))
}

/// The evidence for a JSON error that went to stdout under `mode`.
pub(crate) fn on_stdout_evidence(mode: &JsonMode, principle: &str, requirement: &str) -> String {
    format!(
        "errors {} are JSON on stdout, not stderr. {principle} sends JSON errors to stderr \
         (`{requirement}`), so an agent reads them from one known stream; write them to stderr.",
        mode.under()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::Audit;
    use crate::audits::behavioral::consistent_envelope::ConsistentEnvelopeAudit;
    use crate::audits::behavioral::json_error_output::JsonErrorOutputAudit;
    use crate::audits::behavioral::json_errors::JsonErrorsAudit;
    use crate::audits::behavioral::tests::test_project_with_sh_script;
    use crate::types::AuditStatus;

    #[test]
    fn bad_flag_constant_is_long_form() {
        assert!(BAD_FLAG.starts_with("--"));
        assert!(BAD_FLAG.len() > 5);
    }

    /// The statuses of the three JSON error audits on `script`: `p2-json-errors`,
    /// `p4-json-error-output`, `p2-consistent-envelope`.
    fn error_rows(script: &str) -> [AuditStatus; 3] {
        let project = test_project_with_sh_script(script);
        let audits: [&dyn Audit; 3] = [
            &JsonErrorsAudit,
            &JsonErrorOutputAudit,
            &ConsistentEnvelopeAudit,
        ];
        audits.map(|audit| audit.run(&project).expect("audit should run").status)
    }

    /// The top-level help and `list --help` of a tool whose JSON mode exists
    /// only on `list`, for a `case "$*"` to fall through to.
    const SUBCOMMAND_ONLY_HELP: &str = r#"
  "list --help")
    printf 'Usage: tool list [OPTIONS]\n\nOptions:\n  --output <FMT>  json|text\n';;
  "--help")
    printf 'Usage: tool [COMMAND]\n\nCommands:\n  list    List items\n\nOptions:\n  -h, --help    Show help\n';;
  *) echo "hello";;
esac
"#;

    fn subcommand_only(cases: &str) -> String {
        format!("case \"$*\" in\n{cases}{SUBCOMMAND_ONLY_HELP}")
    }

    #[test]
    fn a_json_mode_only_on_a_subcommand_puts_all_three_error_audits_on_it() {
        let script = subcommand_only(
            r#"  "list --this-flag-does-not-exist-anc --output json --help")
    echo '{"error":"BadFlag","kind":"usage","message":"unknown flag found."}' >&2; exit 2;;
  "list --help --output json") echo '{"kind":"list","data":[]}';;
"#,
        );
        assert_eq!(
            error_rows(&script),
            [AuditStatus::Pass, AuditStatus::Pass, AuditStatus::Pass]
        );
    }

    #[test]
    fn a_subcommand_error_in_plain_text_is_graded_and_names_the_subcommand() {
        let script = subcommand_only(
            r#"  "list --this-flag-does-not-exist-anc --output json --help")
    echo "error: unknown flag" >&2; exit 2;;
"#,
        );
        let note = "`list --help` declares this JSON mode, and the top-level --help declares \
                    none. P2 counts any flag that selects JSON as a JSON output mode, and this \
                    requirement applies under it.";
        let [errors, output, envelope] = error_rows(&script);
        match errors {
            AuditStatus::Fail(msg) => {
                assert!(msg.contains("under `list --output json`"), "{msg}");
                assert!(msg.ends_with(note), "{msg}");
            }
            other => panic!("expected Fail, got {other:?}"),
        }
        match output {
            AuditStatus::Warn(msg) => {
                assert!(msg.contains("under `list --output json`"), "{msg}");
                assert!(msg.ends_with(note), "{msg}");
            }
            other => panic!("expected Warn, got {other:?}"),
        }
        match envelope {
            AuditStatus::Skip(msg) => assert!(msg.contains("success-mode"), "{msg}"),
            other => panic!("expected Skip, got {other:?}"),
        }
    }

    #[test]
    fn a_subcommand_probe_never_runs_without_help_and_a_parser_that_answers_help_is_not_graded() {
        // Prints a passing error for any call on `list` without `--help`, the
        // one way a probe could reach the subcommand's own behavior.
        let script = r#"
case "$*" in
  "list --help"|list*--help*)
    printf 'Usage: tool list [OPTIONS]\n\nOptions:\n  --output <FMT>  json|text\n';;
  list*)
    echo '{"error":"BadFlag","kind":"usage","message":"ran without --help."}' >&2; exit 2;;
  "--help")
    printf 'Usage: tool [COMMAND]\n\nCommands:\n  list    List items\n';;
  *) echo "hello";;
esac
"#;
        for status in error_rows(script) {
            match status {
                AuditStatus::Skip(msg) => assert!(
                    msg.contains("answered --help rather than rejecting the flag"),
                    "{msg}"
                ),
                other => panic!("expected Skip, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_top_level_output_flag_that_writes_a_file_falls_through_to_the_subcommand() {
        let script = r#"
case "$*" in
  "list --this-flag-does-not-exist-anc --format json --help")
    echo '{"error":"BadFlag","kind":"usage","message":"unknown flag found."}' >&2; exit 2;;
  "list --help")
    printf 'Usage: tool list [OPTIONS]\n\nOptions:\n  --format <F>  Output format (text, json)\n';;
  "--help")
    printf 'Usage: tool [COMMAND]\n\nCommands:\n  list    List items\n\nOptions:\n  -o, --output <FILE>    Write to FILE\n';;
  *) echo "hello";;
esac
"#;
        let [errors, ..] = error_rows(script);
        assert_eq!(errors, AuditStatus::Pass);
    }

    #[test]
    fn a_top_level_json_alias_keeps_the_probes_at_the_top_level() {
        // rg's shape: the subcommand search never runs.
        let script = r#"
case "$*" in
  "--this-flag-does-not-exist-anc --json")
    echo '{"error":"BadFlag","kind":"usage","message":"unknown flag found."}' >&2; exit 2;;
  "--help") printf 'Usage: tool [OPTIONS]\n\nOptions:\n      --json    Print JSON\n';;
  *) echo "hello";;
esac
"#;
        let [errors, output, _] = error_rows(script);
        assert_eq!(errors, AuditStatus::Pass);
        assert_eq!(output, AuditStatus::Pass);
    }

    /// Hono CLI 1.0.0's answer to the bad-flag probe: no JSON flag in its help,
    /// exit 1, an envelope where an error parser would write.
    const HONO_ERROR: &str = r#"{"ok":false,"error":{"code":"INVALID_ARGUMENTS","message":"unknown option '--this-flag-does-not-exist-anc'","suggestions":["Check the usage: hono <command> --help"]}}"#;

    /// A tool whose help declares no JSON flag and whose bad-flag error is
    /// `error`, written to `redirect` (`""` for stdout, `">&2"` for stderr).
    fn json_by_default(error: &str, redirect: &str) -> String {
        format!(
            r#"case "$*" in
  "--this-flag-does-not-exist-anc")
    cat <<'EOF' {redirect}
{error}
EOF
    exit 1;;
  "docs --help"|"request --help")
    printf 'Usage: hono docs [options]\n\nOptions:\n  -h, --help  display help for command\n';;
  *)
    printf 'Usage: hono [options] [command]\n\nOptions:\n  -V, --version  output the version number\n  -h, --help     display help for command\n\nCommands:\n  docs     Display documentation\n  request  Send a request to an app\n';;
esac
"#
        )
    }

    fn assert_by_default(msg: &str) {
        assert!(msg.contains("by default"), "{msg}");
        assert!(msg.contains("with no flag"), "{msg}");
        assert!(!msg.contains("``"), "{msg}");
    }

    #[test]
    fn errors_that_are_json_by_default_on_stdout_fail_the_must_and_warn_the_should() {
        let [errors, output, envelope] = error_rows(&json_by_default(HONO_ERROR, ""));
        match errors {
            AuditStatus::Fail(msg) => {
                assert_by_default(&msg);
                assert!(msg.contains("on stdout, not stderr"), "{msg}");
                assert!(msg.contains("p2-must-json-errors"), "{msg}");
            }
            other => panic!("expected Fail, got {other:?}"),
        }
        match output {
            AuditStatus::Warn(msg) => {
                assert_by_default(&msg);
                assert!(msg.contains("on stdout, not stderr"), "{msg}");
                assert!(msg.contains("p4-should-json-error-output"), "{msg}");
            }
            other => panic!("expected Warn, got {other:?}"),
        }
        match envelope {
            AuditStatus::Skip(msg) => {
                assert!(msg.contains("success-mode"), "{msg}");
                assert_by_default(&msg);
            }
            other => panic!("expected Skip, got {other:?}"),
        }
    }

    #[test]
    fn errors_that_are_json_by_default_on_stderr_pass_the_must_and_the_should() {
        let [errors, output, _] = error_rows(&json_by_default(HONO_ERROR, ">&2"));
        assert_eq!(errors, AuditStatus::Pass);
        assert_eq!(output, AuditStatus::Pass);
    }

    #[test]
    fn a_json_by_default_tool_with_matching_envelopes_passes_the_consistent_envelope() {
        let script = r#"case "$*" in
  "--this-flag-does-not-exist-anc")
    echo '{"ok":false,"error":{"code":"INVALID_ARGUMENTS","message":"unknown option found."}}' >&2; exit 1;;
  *) echo '{"ok":true,"data":[]}';;
esac
"#;
        assert_eq!(
            error_rows(script),
            [AuditStatus::Pass, AuditStatus::Pass, AuditStatus::Pass]
        );
    }

    #[test]
    fn a_plain_text_error_and_no_json_flag_skips_all_three_even_with_stdout_json() {
        let script = r#"case "$*" in
  "--this-flag-does-not-exist-anc") echo "error: unknown option" >&2; exit 2;;
  *) echo '{"ok":true,"data":[]}';;
esac
"#;
        for status in error_rows(script) {
            match status {
                AuditStatus::Skip(msg) => assert!(
                    msg.starts_with(
                        "no option definition in --help, or in the --help of a top-level \
                         subcommand, declares a JSON mode"
                    ),
                    "{msg}"
                ),
                other => panic!("expected Skip, got {other:?}"),
            }
        }
    }

    #[test]
    fn an_exit_0_answer_is_not_an_error_so_the_tool_is_not_json_by_default() {
        for redirect in ["", ">&2"] {
            let script = format!(
                r#"case "$*" in
  "--this-flag-does-not-exist-anc") echo '{{"ok":true,"data":[]}}' {redirect}; exit 0;;
  *) echo "hello";;
esac
"#
            );
            for status in error_rows(&script) {
                match status {
                    AuditStatus::Skip(msg) => assert!(
                        msg.starts_with(
                            "no option definition in --help, or in the --help of a top-level \
                             subcommand, declares a JSON mode"
                        ),
                        "{msg}"
                    ),
                    other => panic!("expected Skip, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn only_a_completed_non_zero_probe_that_printed_a_json_object_is_a_json_error() {
        let object = r#"{"ok":false}"#;
        let result = |exit_code, status, stdout: &str, stderr: &str| RunResult {
            exit_code,
            stdout: stdout.into(),
            stderr: stderr.into(),
            status,
            stdout_truncated: false,
            stderr_truncated: false,
        };
        assert!(is_json_error(&result(Some(1), RunStatus::Ok, object, "")));
        assert!(is_json_error(&result(Some(2), RunStatus::Ok, "", object)));
        assert!(!is_json_error(&result(Some(0), RunStatus::Ok, object, "")));
        assert!(!is_json_error(&result(None, RunStatus::Ok, object, "")));
        assert!(!is_json_error(&result(Some(1), RunStatus::Ok, "[1]", "")));
        assert!(!is_json_error(&result(
            Some(1),
            RunStatus::Timeout,
            object,
            ""
        )));
        assert!(!is_json_error(&result(
            Some(139),
            RunStatus::Crash { signal: 11 },
            object,
            ""
        )));
    }

    #[test]
    fn a_json_array_is_not_an_object_so_the_tool_is_not_json_by_default() {
        let script = r#"case "$*" in
  "--this-flag-does-not-exist-anc") echo '["unknown option"]' >&2; exit 2;;
  *) echo "hello";;
esac
"#;
        for status in error_rows(script) {
            assert!(matches!(status, AuditStatus::Skip(_)), "{status:?}");
        }
    }

    #[test]
    fn a_declared_flag_wins_over_errors_that_are_json_with_no_flag() {
        let script = r#"case "$*" in
  "--this-flag-does-not-exist-anc --output json") echo "error: unknown option" >&2; exit 2;;
  "--this-flag-does-not-exist-anc") echo '{"error":"BadFlag","kind":"usage","message":"unknown flag found."}'; exit 2;;
  "--help") printf 'Usage: tool [OPTIONS]\n\nOptions:\n  -o, --output <FMT>  text or json\n';;
  *) echo "hello";;
esac
"#;
        let [errors, output, _] = error_rows(script);
        match errors {
            AuditStatus::Fail(msg) => {
                assert!(msg.contains("under `--output json`"), "{msg}");
                assert!(!msg.contains("by default"), "{msg}");
            }
            other => panic!("expected Fail, got {other:?}"),
        }
        match output {
            AuditStatus::Warn(msg) => assert!(msg.contains("under `--output json`"), "{msg}"),
            other => panic!("expected Warn, got {other:?}"),
        }
    }

    #[test]
    fn no_json_mode_anywhere_skips_and_says_where_it_looked() {
        let script = r#"
case "$*" in
  "list --help") printf 'Usage: tool list [OPTIONS]\n\nOptions:\n  -h, --help    Show help\n';;
  "--help") printf 'Usage: tool [COMMAND]\n\nCommands:\n  list    List items\n';;
  *) echo "hello";;
esac
"#;
        for status in error_rows(script) {
            match status {
                AuditStatus::Skip(msg) => assert!(
                    msg.starts_with(
                        "no option definition in --help, or in the --help of a top-level \
                         subcommand, declares a JSON mode"
                    ),
                    "{msg}"
                ),
                other => panic!("expected Skip, got {other:?}"),
            }
        }
    }
}
