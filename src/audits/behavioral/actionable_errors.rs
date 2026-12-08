//! Audit: `p4-must-actionable-errors`.
//!
//! Error messages must name what failed, why, and what to do next — not just
//! "request failed" or "invalid arg". Behaviorally we read the bad-flag
//! probe's error: stderr when it is non-empty, else stdout when the probe
//! exited non-zero and stdout is a JSON error envelope carrying the three
//! roles `p2-must-json-errors` reads (discriminant, type identifier,
//! message). The error passes when it contains a hint phrase from a curated
//! list, or when it is such an envelope with a non-empty remediation field.
//! Clap's default diagnostic shape (`error: unexpected argument ... For more
//! information, try '--help'`) satisfies the rubric; bare one-liners do not.

use crate::audit::Audit;
use crate::audits::behavioral::error_probe::probe_bad_invocation;
use crate::audits::behavioral::json_errors::{classify_envelope, envelope_fields};
use crate::project::Project;
use crate::runner::{RunResult, RunStatus};
use crate::types::{AuditGroup, AuditLayer, AuditResult, AuditStatus, Confidence};
use serde_json::{Map, Value};

/// Hint phrases — substrings that suggest the error message tells the user
/// what to do next. Case-insensitive. Curated against clap, argparse, click,
/// and cobra default diagnostics; small enough to inspect on review and
/// large enough to avoid false-Fail on idiomatic CLIs.
const HINT_PHRASES: &[&str] = &[
    "try ",
    "use ",
    "expected ",
    "did you mean",
    "see ",
    "run ",
    "for more",
    "tip:",
    "help:",
    "hint:",
    "suggestion:",
    "available ",
];

/// Field names whose non-empty value is a JSON error envelope's remediation,
/// read at the depths the role classifier reads. Case-insensitive match.
const REMEDIATION_FIELD_NAMES: &[&str] = &[
    "suggestion",
    "suggestions",
    "hint",
    "hints",
    "next_step",
    "remediation",
];

pub struct ActionableErrorsAudit;

impl Audit for ActionableErrorsAudit {
    fn id(&self) -> &str {
        "p4-actionable-errors"
    }

    fn label(&self) -> &'static str {
        "Error messages include a hint or remediation phrase"
    }

    fn group(&self) -> AuditGroup {
        AuditGroup::P4
    }

    fn layer(&self) -> AuditLayer {
        AuditLayer::Behavioral
    }

    fn covers(&self) -> &'static [&'static str] {
        &["p4-must-actionable-errors"]
    }

    fn applicable(&self, project: &Project) -> bool {
        project.runner.is_some()
    }

    fn run(&self, project: &Project) -> anyhow::Result<AuditResult> {
        let result = probe_bad_invocation(project.runner_ref());
        let (status, pass_evidence) = audit_actionable_errors(&result);
        Ok(AuditResult {
            id: self.id().to_string(),
            label: self.label().into(),
            group: self.group(),
            layer: self.layer(),
            status,
            confidence: Confidence::Medium,
            mitigation: None,
            config_hint: None,
            row_statuses: Vec::new(),
            pass_evidence,
        })
    }
}

/// The status, plus the Pass evidence when the error was read from stdout.
pub(crate) fn audit_actionable_errors(result: &RunResult) -> (AuditStatus, Option<String>) {
    if let RunStatus::Crash { signal } = result.status {
        return (
            AuditStatus::Fail(format!(
                "binary crashed on bad invocation (signal {signal}); no error \
                 message to evaluate."
            )),
            None,
        );
    }
    let stderr = result.stderr.trim();
    if !stderr.is_empty() {
        return (
            grade(stderr, error_envelope(stderr).as_ref(), "stderr"),
            None,
        );
    }
    let stdout = result.stdout.trim();
    let rejected = result.status == RunStatus::Ok && result.exit_code != Some(0);
    let envelope = if rejected {
        error_envelope(stdout)
    } else {
        None
    };
    let Some(envelope) = envelope else {
        let why = if rejected {
            "stdout held no structured error (a JSON object carrying a \
             discriminant, a type identifier, and a message)"
        } else {
            "the probe did not exit non-zero, so stdout was not read as an error"
        };
        return (
            AuditStatus::Fail(format!(
                "stderr was empty on bad invocation, and {why}. Argument \
                 parsers must explain why the input was rejected — silent \
                 failure forces the agent to guess."
            )),
            None,
        );
    };
    let status = grade(stdout, Some(&envelope), "stdout");
    let evidence = (status == AuditStatus::Pass).then(|| {
        "the error came on stdout as a JSON error envelope, with stderr empty.".to_string()
    });
    (status, evidence)
}

fn grade(text: &str, envelope: Option<&Map<String, Value>>, stream: &str) -> AuditStatus {
    let lower = text.to_lowercase();
    if HINT_PHRASES.iter().any(|phrase| lower.contains(phrase))
        || envelope.is_some_and(has_remediation)
    {
        return AuditStatus::Pass;
    }
    let phrases = HINT_PHRASES.join(", ");
    match envelope {
        None => AuditStatus::Fail(format!(
            "{stream} lacks a hint phrase. Looked for one of: {phrases}. Error \
             messages must name what to do next, not just the symptom."
        )),
        Some(_) => AuditStatus::Fail(format!(
            "the JSON error on {stream} has no non-empty remediation field ({}) \
             and lacks a hint phrase. Looked for one of: {phrases}. Error \
             messages must name what to do next, not just the symptom.",
            REMEDIATION_FIELD_NAMES.join(", ")
        )),
    }
}

/// `text` as a JSON object carrying all three roles `p2-must-json-errors`
/// reads.
fn error_envelope(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(text) {
        Ok(Value::Object(obj)) if classify_envelope(&obj).complete() => Some(obj),
        _ => None,
    }
}

fn has_remediation(envelope: &Map<String, Value>) -> bool {
    envelope_fields(envelope).any(|(name, value)| {
        REMEDIATION_FIELD_NAMES
            .iter()
            .any(|field| field.eq_ignore_ascii_case(name))
            && has_text(value)
    })
}

fn has_text(value: &Value) -> bool {
    match value {
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(items) => items.iter().any(has_text),
        Value::Object(fields) => fields.values().any(has_text),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_result(stderr: &str, exit_code: i32) -> RunResult {
        streams(stderr, "", exit_code)
    }

    fn streams(stderr: &str, stdout: &str, exit_code: i32) -> RunResult {
        RunResult {
            exit_code: Some(exit_code),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            status: RunStatus::Ok,
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    fn verdict(result: &RunResult) -> (AuditStatus, Option<String>) {
        audit_actionable_errors(result)
    }

    fn status(result: &RunResult) -> AuditStatus {
        verdict(result).0
    }

    // Hono CLI 1.0.0's answer to the bad-flag probe: exit 1, stderr empty.
    const HONO_ERROR: &str = r#"{
  "ok": false,
  "error": {
    "code": "INVALID_ARGUMENTS",
    "message": "unknown option '--this-flag-does-not-exist-anc'",
    "suggestions": [
      "Check the usage: hono <command> --help"
    ]
  }
}"#;

    const ENVELOPE_WITHOUT_REMEDIATION: &str = r#"{"ok": false, "error": {"code": "INVALID_ARGUMENTS", "message": "unknown option '--this-flag-does-not-exist-anc'"}}"#;

    #[test]
    fn pass_on_a_json_error_with_suggestions_on_stdout_when_stderr_is_empty() {
        let (status, evidence) = verdict(&streams("", HONO_ERROR, 1));
        assert_eq!(status, AuditStatus::Pass);
        let evidence = evidence.expect("a Pass read from stdout names the stream");
        assert!(
            evidence.contains("stdout") && evidence.contains("stderr empty"),
            "{evidence}"
        );
    }

    #[test]
    fn pass_on_a_json_error_with_suggestions_on_stderr() {
        assert_eq!(
            verdict(&streams(HONO_ERROR, "", 1)),
            (AuditStatus::Pass, None)
        );
    }

    #[test]
    fn fail_on_a_json_error_on_stdout_without_a_remediation_field_or_hint_phrase() {
        match status(&streams("", ENVELOPE_WITHOUT_REMEDIATION, 1)) {
            AuditStatus::Fail(msg) => {
                assert!(
                    msg.contains("stdout") && msg.contains("remediation field"),
                    "{msg}"
                );
            }
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn fail_on_an_empty_remediation_field() {
        let empty =
            ENVELOPE_WITHOUT_REMEDIATION.replace("}}", r#", "suggestions": [""], "hint": " "}}"#);
        match status(&streams("", &empty, 1)) {
            AuditStatus::Fail(msg) => assert!(msg.contains("remediation field"), "{msg}"),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn fail_on_plain_text_on_stdout_when_stderr_is_empty() {
        let help =
            "Usage: hono [options] <command>\n\nRun 'hono <command> --help' for more information.";
        match status(&streams("", help, 1)) {
            AuditStatus::Fail(msg) => {
                assert!(
                    msg.contains("stderr was empty")
                        && msg.contains("stdout held no structured error"),
                    "{msg}"
                );
            }
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn fail_on_json_on_stdout_without_the_three_roles() {
        let partial = r#"{"error": "bad flag", "suggestions": ["Check the usage"]}"#;
        match status(&streams("", partial, 1)) {
            AuditStatus::Fail(msg) => {
                assert!(msg.contains("stdout held no structured error"), "{msg}")
            }
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn an_object_valued_next_step_is_a_remediation_only_when_it_holds_text() {
        let envelope = |next_step: &str| {
            format!(
                r#"{{"kind":"usage","error":"unknown-flag","message":"unknown flag '--bad'","exit_code":2,"next_step":{next_step}}}"#
            )
        };
        let with_text = envelope(r#"{"action":"show-help","command":"anc --help"}"#);
        assert_eq!(
            verdict(&streams(&with_text, "", 2)),
            (AuditStatus::Pass, None)
        );

        let blank = envelope(r#"{"action":"","command":" "}"#);
        match status(&streams(&blank, "", 2)) {
            AuditStatus::Fail(msg) => assert!(msg.contains("remediation field"), "{msg}"),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn stdout_is_not_an_error_unless_the_probe_exited_non_zero() {
        let ready =
            r#"{"status":"ready","name":"mytool","description":"Run mytool help to see commands"}"#;
        match status(&streams("", ready, 0)) {
            AuditStatus::Fail(msg) => {
                assert!(
                    msg.contains("stderr was empty") && msg.contains("did not exit non-zero"),
                    "{msg}"
                );
            }
            other => panic!("expected Fail, got {other:?}"),
        }

        let timed_out = RunResult {
            exit_code: None,
            status: RunStatus::Timeout,
            ..streams("", HONO_ERROR, 1)
        };
        match status(&timed_out) {
            AuditStatus::Fail(msg) => assert!(msg.contains("did not exit non-zero"), "{msg}"),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn plain_stderr_is_the_error_even_when_stdout_holds_a_json_error() {
        match status(&streams("error: bad input", HONO_ERROR, 1)) {
            AuditStatus::Fail(msg) => assert!(msg.contains("stderr lacks a hint phrase"), "{msg}"),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn pass_on_clap_default_message() {
        // Real clap output captured from anc --bad-flag.
        let stderr =
            "error: unexpected argument '--bad' found\n\nFor more information, try '--help'.";
        assert_eq!(status(&fake_result(stderr, 2)), AuditStatus::Pass);
    }

    #[test]
    fn pass_on_did_you_mean() {
        let stderr = "error: unknown subcommand 'lis'\n  did you mean 'list'?";
        assert_eq!(status(&fake_result(stderr, 2)), AuditStatus::Pass);
    }

    #[test]
    fn pass_on_use_hint() {
        let stderr = "error: invalid value\n  use --format=json|text";
        assert_eq!(status(&fake_result(stderr, 2)), AuditStatus::Pass);
    }

    #[test]
    fn fail_on_bare_message() {
        let stderr = "error: bad input";
        match status(&fake_result(stderr, 2)) {
            AuditStatus::Fail(msg) => assert!(msg.contains("hint phrase")),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn fail_on_empty_stderr() {
        match status(&fake_result("", 2)) {
            AuditStatus::Fail(msg) => assert!(msg.contains("stderr was empty")),
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn fail_on_crash() {
        let result = RunResult {
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            status: RunStatus::Crash { signal: 11 },
            stdout_truncated: false,
            stderr_truncated: false,
        };
        match status(&result) {
            AuditStatus::Fail(msg) => assert!(msg.contains("crashed")),
            other => panic!("expected Fail, got {other:?}"),
        }
    }
}
