//! Audit: Detect `.parse().unwrap()` patterns.
//!
//! Principle: P4 (Actionable Errors) — Parsing user input should use
//! proper error handling, not panicking unwraps. Prefer `?` or `match`.
//!
//! Only flags `.parse().unwrap()` — `.parse().expect()` is not flagged because
//! the developer has already considered the error case and provided a message.
//! A call inside a `#[cfg(test)]`-gated item counts only when the run reads
//! test code (`--include-tests`), as for `code-unwrap`.

use std::sync::LazyLock;

use ast_grep_core::Pattern;
use ast_grep_language::Rust;

use crate::audit::Audit;
use crate::audits::source::pass::{self, Scanner, SourceFile, SourceScan};
use crate::project::{Language, Project};
use crate::types::{AuditGroup, AuditLayer, AuditResult, AuditStatus, Confidence};

use super::unwrap::is_test_gated;

static PATTERN: LazyLock<Pattern> = LazyLock::new(|| Pattern::new("$RECV.parse().unwrap()", Rust));

/// Audit trait implementation for parse-unwrap detection.
#[derive(Debug)]
pub struct TryParseAudit;

impl Audit for TryParseAudit {
    fn id(&self) -> &str {
        "p4-try-parse"
    }

    fn label(&self) -> &'static str {
        "No .parse().unwrap()"
    }

    fn group(&self) -> AuditGroup {
        AuditGroup::P4
    }

    fn layer(&self) -> AuditLayer {
        AuditLayer::Source
    }

    fn covers(&self) -> &'static [&'static str] {
        &["p4-must-try-parse"]
    }

    fn applicable(&self, project: &Project) -> bool {
        project.has_language(Language::Rust)
    }

    fn scanner(&self) -> Option<Scanner<'_>> {
        Some(Scanner::Rust(self))
    }

    fn run(&self, project: &Project) -> anyhow::Result<AuditResult> {
        let mut all_evidence = Vec::new();

        for (_, status) in pass::findings(project, Language::Rust, Rust, self) {
            if let AuditStatus::Warn(evidence) = status {
                all_evidence.push(evidence);
            }
        }

        let status = if all_evidence.is_empty() {
            AuditStatus::Pass
        } else {
            AuditStatus::Warn(all_evidence.join("\n"))
        };

        Ok(AuditResult {
            id: self.id().to_string(),
            label: self.label().into(),
            group: self.group(),
            layer: self.layer(),
            status,
            confidence: Confidence::High,
            mitigation: None,
            config_hint: None,
            row_statuses: Vec::new(),
            pass_evidence: None,
        })
    }
}

impl SourceScan<Rust> for TryParseAudit {
    type Finding = AuditStatus;

    fn scan(&self, file: &SourceFile<'_, Rust>) -> AuditStatus {
        audit_try_parse(file)
    }
}

/// Audit one file for `.parse().unwrap()`.
pub(crate) fn audit_try_parse(file: &SourceFile<'_, Rust>) -> AuditStatus {
    let label = file.label();
    let evidence: Vec<String> = file
        .root()
        .find_all(&*PATTERN)
        .filter(|m| file.include_tests() || !is_test_gated(m))
        .map(|m| {
            let pos = m.start_pos();
            format!(
                "{label}:{}:{} — {}",
                pos.line() + 1,
                pos.column(&m) + 1,
                m.text()
            )
        })
        .collect();

    if evidence.is_empty() {
        AuditStatus::Pass
    } else {
        AuditStatus::Warn(evidence.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_when_no_parse_unwrap() {
        let source = r#"
fn parse_port(s: &str) -> Result<u16, std::num::ParseIntError> {
    s.parse()
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/config.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn pass_with_question_mark() {
        let source = r#"
fn parse_port(s: &str) -> anyhow::Result<u16> {
    let port: u16 = s.parse()?;
    Ok(port)
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/config.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn warn_with_parse_unwrap() {
        let source = r#"
fn main() {
    let port: u16 = args[1].parse().unwrap();
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/main.rs"));
        assert!(matches!(status, AuditStatus::Warn(_)));
        if let AuditStatus::Warn(evidence) = &status {
            assert!(evidence.contains("parse().unwrap()"));
            assert!(evidence.contains("src/main.rs"));
        }
    }

    #[test]
    fn pass_with_parse_expect() {
        // .parse().expect() is acceptable — the developer already considered the error
        let source = r#"
fn main() {
    let port: u16 = args[1].parse().expect("bad port");
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/main.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn warn_counts_multiple() {
        let source = r#"
fn main() {
    let port: u16 = args[1].parse().unwrap();
    let count: usize = args[2].parse().unwrap();
    let timeout: u64 = args[3].parse().expect("bad timeout");
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/main.rs"));
        if let AuditStatus::Warn(evidence) = &status {
            // Only .parse().unwrap() lines are flagged, not .expect()
            assert_eq!(evidence.lines().count(), 2);
        } else {
            panic!("Expected Warn");
        }
    }

    #[test]
    fn a_parse_unwrap_in_an_inline_test_module_counts_only_with_include_tests() {
        let source = r#"
fn parse_port(s: &str) -> Result<u16, std::num::ParseIntError> {
    s.parse()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses() {
        let port: u16 = "8080".parse().unwrap();
        assert_eq!(port, 8080);
    }
}
"#;
        assert_eq!(
            audit_try_parse(&pass::rust(source, "src/config.rs")),
            AuditStatus::Pass
        );

        let file = SourceFile::parse(std::path::Path::new("src/config.rs"), source, Rust, true);
        match audit_try_parse(&file) {
            AuditStatus::Warn(evidence) => {
                assert!(evidence.contains("src/config.rs:10:"), "{evidence}")
            }
            other => panic!("expected Warn, got {other:?}"),
        }
    }

    #[test]
    fn a_parse_unwrap_outside_test_code_warns_beside_a_test_module() {
        let source = r#"
#[cfg(test)]
mod parse_tests;

fn main() {
    let port: u16 = args[1].parse().unwrap();
}

#[cfg(test)]
mod tests {
    fn fixture() -> u16 {
        "8080".parse().unwrap()
    }
}
"#;
        match audit_try_parse(&pass::rust(source, "src/main.rs")) {
            AuditStatus::Warn(evidence) => {
                assert_eq!(evidence.lines().count(), 1, "{evidence}");
                assert!(evidence.starts_with("src/main.rs:6:"), "{evidence}");
            }
            other => panic!("expected Warn, got {other:?}"),
        }
    }

    #[test]
    fn pass_with_match_on_parse() {
        let source = r#"
fn parse_port(s: &str) -> u16 {
    match s.parse::<u16>() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Invalid port: {e}");
            std::process::exit(1);
        }
    }
}
"#;
        let status = audit_try_parse(&pass::rust(source, "src/config.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn applicable_for_rust() {
        let audit = TryParseAudit;
        let dir = std::env::temp_dir().join(format!("anc-tryparse-rust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test dir");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .expect("write test Cargo.toml");
        let project = Project::discover(&dir).expect("discover test project");
        assert!(audit.applicable(&project));
    }

    #[test]
    fn not_applicable_for_python() {
        let audit = TryParseAudit;
        let dir = std::env::temp_dir().join(format!("anc-tryparse-py-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test dir");
        std::fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .expect("write test pyproject.toml");
        let project = Project::discover(&dir).expect("discover test project");
        assert!(!audit.applicable(&project));
    }
}
