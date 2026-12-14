//! Every Rust source audit that skips test code skips it in each shape a
//! `cfg(test)` gate takes, and reads it once the run passes `--include-tests`.
//! The audits come from `all_rust_audits`, so a new one fails here until it
//! has a planted violation or is named as an audit that reads test code.

use std::fs;
use std::path::Path;

use agentnative::audits::source::rust::all_rust_audits;
use agentnative::project::Project;
use agentnative::types::AuditStatus;

/// One violation per audit that skips test code, written as an item.
const PLANTS: &[(&str, &str)] = &[
    (
        "code-unwrap",
        "fn planted() { std::env::args().next().unwrap(); }",
    ),
    (
        "p4-try-parse",
        "fn planted() -> u32 { \"1\".parse().unwrap() }",
    ),
    ("p4-exit-codes", "fn planted() { std::process::exit(3); }"),
    ("p4-process-exit", "fn planted() { std::process::exit(3); }"),
    ("p7-naked-println", "fn planted() { println!(\"x\"); }"),
    (
        "p7-output-clamping",
        "fn planted(items: &[u32]) { for item in items.iter() { let _ = item; } }",
    ),
    (
        "p1-headless-auth",
        "fn planted() { let _ = webbrowser::open(\"https://example.com\"); }",
    ),
    (
        "p1-prompt-tty-source",
        "fn planted() { let _ = dialoguer::Confirm::new().interact(); }",
    ),
];

/// Audits that read test code, and why.
const READS_TEST_CODE: &[(&str, &str)] = &[
    ("p6-no-color", "credits a NO_COLOR read; flags no line"),
    ("p4-error-types", "credits an error enum; flags no line"),
    (
        "p2-structured-output",
        "credits an output format enum; flags no line",
    ),
    (
        "p2-output-module",
        "credits an output module; flags no line",
    ),
    (
        "p4-enumerate-valid-set",
        "credits a closed-set declaration; flags no line",
    ),
    (
        "p6-global-flags",
        "reads clap flag definitions wherever they sit",
    ),
    (
        "p1-env-flags-source",
        "reads clap flag definitions wherever they sit",
    ),
    ("p6-no-pager", "its pager trigger reads the whole file"),
    ("p6-timeout", "reads each file as text, never parsed"),
    (
        "p1-tty-detection-source",
        "reads each file as text, never parsed",
    ),
    ("p6-sigterm", "reads each file as text, never parsed"),
];

/// The plant in production code, which every audit flags with or without tests.
const PRODUCTION: &str = "pub fn production() {}\n\n{plant}\n";

/// Each shape of test-only code, with `{plant}` where the violation goes.
const SHAPES: &[(&str, &str)] = &[
    (
        "an inline test module",
        "pub fn production() {}\n\n#[cfg(test)]\nmod tests {\n{plant}\n}\n",
    ),
    (
        "a file opening with #![cfg(test)]",
        "#![cfg(test)]\n\nuse std::env;\n\n{plant}\n",
    ),
    (
        "a module opening with #![cfg(test)]",
        "pub fn production() {}\n\nmod helpers {\n    #![cfg(test)]\n\n    use std::env;\n\n{plant}\n}\n",
    ),
];

fn flags(status: &AuditStatus) -> bool {
    matches!(status, AuditStatus::Warn(_) | AuditStatus::Fail(_))
}

fn crate_with(dir: &Path, planted: &str) {
    fs::create_dir_all(dir.join("src")).expect("create src");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"planted\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(dir.join("src/main.rs"), "mod planted;\n\nfn main() {}\n").expect("write main.rs");
    fs::write(dir.join("src/planted.rs"), planted).expect("write planted.rs");
}

/// A crate whose `src/planted.rs` is `template` with `plant` in it, and the
/// project discovered there without test code.
fn planted(template: &str, plant: &str) -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().expect("tempdir");
    crate_with(dir.path(), &template.replace("{plant}", plant));
    let project = Project::discover_with_tests(dir.path(), false).expect("discover planted crate");
    (dir, project)
}

#[test]
fn every_rust_source_audit_plants_a_violation_or_reads_test_code() {
    let catalog: Vec<String> = all_rust_audits()
        .iter()
        .map(|audit| audit.id().to_string())
        .collect();
    let listed: Vec<&str> = PLANTS
        .iter()
        .chain(READS_TEST_CODE)
        .map(|(id, _)| *id)
        .collect();
    let unlisted: Vec<&String> = catalog
        .iter()
        .filter(|id| !listed.contains(&id.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "plant a violation for each of these in PLANTS, or name it in READS_TEST_CODE: {unlisted:?}"
    );
    let stale: Vec<&&str> = listed
        .iter()
        .filter(|id| !catalog.iter().any(|known| known == *id))
        .collect();
    assert!(
        stale.is_empty(),
        "no Rust source audit has these ids: {stale:?}"
    );
    let twice: Vec<&&str> = PLANTS
        .iter()
        .map(|(id, _)| id)
        .filter(|id| READS_TEST_CODE.iter().any(|(other, _)| other == *id))
        .collect();
    assert!(
        twice.is_empty(),
        "listed both as gated and as reading test code: {twice:?}"
    );
}

#[test]
fn a_violation_in_test_code_counts_only_with_include_tests() {
    let audits = all_rust_audits();
    let mut wrong: Vec<String> = Vec::new();
    for (id, plant) in PLANTS {
        let audit = audits
            .iter()
            .find(|audit| audit.id() == *id)
            .expect("PLANTS names a catalog audit");
        let (_dir, project) = planted(PRODUCTION, plant);
        let shipped = audit.run(&project).expect("run on production code").status;
        if !flags(&shipped) {
            wrong.push(format!("{id}, production code: {shipped:?}"));
        }
        for (shape, template) in SHAPES {
            let (_dir, mut project) = planted(template, plant);
            let skipped = audit.run(&project).expect("run without tests").status;
            if flags(&skipped) {
                wrong.push(format!(
                    "{id}, {shape}, without --include-tests: {skipped:?}"
                ));
            }
            project.include_tests = true;
            let read = audit.run(&project).expect("run with tests").status;
            if !flags(&read) {
                wrong.push(format!("{id}, {shape}, with --include-tests: {read:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
