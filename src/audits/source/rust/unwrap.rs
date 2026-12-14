//! Audit: Detect `.unwrap()` calls in Rust source.
//!
//! Maps to: audit-code-unwrap from the existing 24 bash audits.
//! Principle: P4 (Actionable Errors) — CLIs should handle errors explicitly.
//!
//! `.unwrap()` calls inside `#[cfg(test)]`-gated items (inline `mod tests`,
//! gated helper functions, gated `impl` blocks, etc.) are exempt by default,
//! matching the convention that test code may panic on assertion failure. The
//! exemption is lifted when `Project::include_tests` is true (the
//! `--include-tests` CLI flag), restoring the original behavior so callers can
//! audit test code on demand.

use ast_grep_core::Node;
use ast_grep_core::tree_sitter::StrDoc;
use ast_grep_language::Rust;

use super::macro_interior;
use crate::audit::Audit;
use crate::audits::source::pass::{self, Scanner, SourceFile, SourceScan};
use crate::project::{Language, Project};
use crate::types::{AuditGroup, AuditLayer, AuditResult, AuditStatus, Confidence, SourceLocation};

/// Audit trait implementation for unwrap detection.
#[derive(Debug)]
pub struct UnwrapAudit;

impl Audit for UnwrapAudit {
    fn id(&self) -> &str {
        "code-unwrap"
    }

    fn label(&self) -> &'static str {
        "No .unwrap() in source"
    }

    fn group(&self) -> AuditGroup {
        AuditGroup::CodeQuality
    }

    fn layer(&self) -> AuditLayer {
        AuditLayer::Source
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
            if let AuditStatus::Fail(evidence) = status {
                all_evidence.push(evidence);
            }
        }

        let status = if all_evidence.is_empty() {
            AuditStatus::Pass
        } else {
            AuditStatus::Fail(all_evidence.join("\n"))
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

impl SourceScan<Rust> for UnwrapAudit {
    type Finding = AuditStatus;

    fn scan(&self, file: &SourceFile<'_, Rust>) -> AuditStatus {
        audit_unwrap(file)
    }
}

/// Audit one file for `.unwrap()` calls.
///
/// Unless the run reads test code, calls inside any `#[cfg(test)]`-gated item
/// are exempt; with it, every `.unwrap()` is flagged regardless of cfg gating.
pub(crate) fn audit_unwrap(file: &SourceFile<'_, Rust>) -> AuditStatus {
    let label = file.label();
    let mut matches = Vec::new();
    walk(
        file.root(),
        &label,
        false,
        file.include_tests(),
        &mut matches,
    );

    if matches.is_empty() {
        AuditStatus::Pass
    } else {
        let evidence = matches
            .iter()
            .map(|m| format!("{}:{}:{} — {}", m.file, m.line, m.column, m.text))
            .collect::<Vec<_>>()
            .join("\n");
        AuditStatus::Fail(evidence)
    }
}

fn walk<'a>(
    node: Node<'a, StrDoc<Rust>>,
    file: &str,
    inside_cfg_test: bool,
    include_cfg_test: bool,
    out: &mut Vec<SourceLocation>,
) {
    let reportable = !inside_cfg_test || include_cfg_test;

    if reportable && let Some(snippet) = unwrap_call_snippet(&node) {
        let pos = node.start_pos();
        out.push(SourceLocation {
            file: file.to_string(),
            line: pos.line() + 1,
            column: pos.column(&node) + 1,
            text: snippet,
        });
    }

    // Macro arguments reach here as a flat `token_tree`, so the plain matcher
    // above never sees the call inside one. The interior module answers for the
    // whole invocation from its outermost tree and declines a nested one, so each
    // call arrives once and no position needs folding here.
    if reportable && node.kind() == "token_tree" {
        out.extend(macro_interior::unwrap_calls_in_interior(
            &node,
            file,
            include_cfg_test,
        ));
    }

    // tree-sitter-rust models `#[cfg(test)]` as an `attribute_item` *sibling*
    // that precedes the item it decorates (not a child of it). Walk children
    // sequentially and propagate "next sibling is cfg(test)-gated" state.
    let mut next_is_cfg_test = false;
    for child in node.children() {
        let kind = child.kind();
        if kind.as_ref() == "attribute_item" || kind.as_ref() == "inner_attribute_item" {
            // Both outer (`#[cfg(test)]`) and inner (`#![cfg(test)]`)
            // attribute kinds are handled uniformly: when the attribute
            // resolves to `cfg(test)`, set the one-shot `next_is_cfg_test`
            // flag so the very next sibling (and only that one) inherits
            // the gate.
            //
            // This is *not* canonical Rust semantics for inner attributes —
            // a real `#![cfg(test)]` at the head of a mod body gates every
            // sibling in that mod body — but the asymmetry is intentional
            // here. Fixing it would require hoisting the gate to the
            // enclosing `mod_item` or making the flag sticky across
            // siblings; both are out of scope for this walker. The
            // resulting behavior (only the next sibling is gated by an
            // inner attribute) is pinned by
            // `inner_attribute_one_shot_consumes_on_use_not_fn`.
            if attribute_text_is_cfg_test(child.text().as_ref()) {
                next_is_cfg_test = true;
            }
            walk(child, file, inside_cfg_test, include_cfg_test, out);
            continue;
        }
        if is_comment(kind.as_ref()) {
            // A comment between an attribute and the item it decorates is a
            // sibling of both, and a doc comment on a test-only item is
            // idiomatic. Consuming the one-shot flag here would report that
            // item's whole body as production code.
            walk(child, file, inside_cfg_test, include_cfg_test, out);
            continue;
        }
        let child_inside = inside_cfg_test || (next_is_cfg_test && is_item_like(kind.as_ref()));
        // The one-shot gate fires on the very next sibling regardless of kind:
        // `#[cfg(test)] use foo;` consumes the flag without gating any later
        // sibling, since `use_declaration` is not item-like in our taxonomy.
        next_is_cfg_test = false;
        walk(child, file, child_inside, include_cfg_test, out);
    }
}

/// Match a `call_expression` whose receiver chain ends in `.unwrap()`.
///
/// Returns the matched snippet (the call text) for evidence reporting. Shared
/// with [`super::macro_interior`] so a call recovered from a macro interior is
/// held to the same test as one the walker matches directly.
pub(super) fn unwrap_call_snippet<'a>(node: &Node<'a, StrDoc<Rust>>) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let text = node.text();
    let trimmed = text.trim_end();
    if !trimmed.ends_with(".unwrap()") {
        return None;
    }
    Some(trimmed.lines().next().unwrap_or(trimmed).trim().to_string())
}

/// Item-like node kinds whose preceding `#[cfg(test)]` attribute gates their
/// bodies. Mirrors tree-sitter-rust's item nodes.
///
/// A macro in item position (`thread_local! { .. }`, `lazy_static! { .. }`) is
/// an item, so `macro_invocation` belongs here: a `#[cfg(test)]` before one
/// gates the calls its body holds.
const ITEM_KINDS: &[&str] = &[
    "macro_invocation",
    "mod_item",
    "function_item",
    "function_signature_item",
    "impl_item",
    "struct_item",
    "enum_item",
    "union_item",
    "trait_item",
    "const_item",
    "static_item",
    "type_item",
    "macro_definition",
];

fn is_item_like(kind: &str) -> bool {
    ITEM_KINDS.contains(&kind)
}

/// Comment kinds the gate steps over. A `///` doc comment is a `line_comment`
/// carrying a marker child, so the two kinds cover every form.
fn is_comment(kind: &str) -> bool {
    kind == "line_comment" || kind == "block_comment"
}

/// Whether `node` sits inside an item a `#[cfg(test)]` attribute gates.
pub(super) fn is_test_gated(node: &Node<'_, StrDoc<Rust>>) -> bool {
    node.ancestors().any(|item| {
        item.prev_all()
            .take_while(|sibling| {
                matches!(
                    sibling.kind().as_ref(),
                    "attribute_item" | "line_comment" | "block_comment"
                )
            })
            .any(|sibling| attribute_text_is_cfg_test(sibling.text().as_ref()))
    })
}

/// Strip `#[ ... ]` / `#![ ... ]` framing and check whether the inner attribute
/// is a `cfg(...)` invocation whose argument tree mentions a bare `test`
/// identifier.
pub(super) fn attribute_text_is_cfg_test(attr: &str) -> bool {
    let trimmed = attr.trim();
    let body = trimmed
        .strip_prefix("#![")
        .or_else(|| trimmed.strip_prefix("#["))
        .and_then(|s| s.strip_suffix(']'))
        .map(str::trim);
    let Some(body) = body else { return false };

    let Some(rest) = body.strip_prefix("cfg") else {
        return false;
    };
    let rest = rest.trim_start();
    let Some(args) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return false;
    };
    cfg_args_contain_test(args, false)
}

/// Walk the textual argument list of a `cfg(...)` attribute looking for a bare
/// `test` predicate. Skips string literals (so `feature = "test"` is rejected)
/// and only matches full identifiers (so `testing_only` / `test_helper` /
/// `cfg(unix)` are rejected). Handles arbitrary nesting under `any(...)`,
/// `all(...)`, and `not(...)`.
///
/// `negated` tracks the polarity inherited from enclosing `not(...)` wrappers:
/// at even parity (`negated = false`) a bare `test` means the item is test-gated;
/// at odd parity (`negated = true`) it means the item is *non*-test-gated
/// (production-only). Only `not(...)` flips polarity on recursion; `any(...)`
/// and `all(...)` preserve it. This is conservative: returning `true` from any
/// recursion claims "this attribute resolves to test-gated"; sibling predicates
/// inside `any(...)` / `all(...)` cannot revoke that claim, so a production
/// item with `cfg(any(not(test), unix))` correctly returns `false`.
pub(super) fn cfg_args_contain_test(args: &str, negated: bool) -> bool {
    let bytes = args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            // Skip string literal, accounting for escapes.
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            #[expect(
                clippy::string_slice,
                reason = "start and i are positions from the ASCII byte scan above"
            )]
            let ident = &args[start..i];
            // After the identifier, skip whitespace to see what follows.
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let next = bytes.get(j).copied();
            #[expect(
                clippy::string_slice,
                reason = "j is a position from the ASCII whitespace scan above"
            )]
            let after_ident = &args[j..];
            if ident == "test" && (next.is_none() || matches!(next, Some(b',') | Some(b')'))) {
                // Bare `test` predicate, followed by a separator (`,`, `)`,
                // or end-of-args). At even parity (`!negated`) the item is
                // test-gated. At odd parity (under a `not(...)`) the
                // predicate means production code; keep scanning sibling
                // predicates in case another one resolves to test-gated.
                if !negated {
                    return true;
                }
                continue;
            } else if (ident == "any" || ident == "all" || ident == "not")
                && next == Some(b'(')
                && let Some(inner) = balanced_parens(after_ident)
            {
                let recurse_negated = match ident {
                    "not" => !negated,
                    _ => negated, // `any` and `all` preserve polarity.
                };
                if cfg_args_contain_test(inner, recurse_negated) {
                    return true;
                }
                i = j + inner.len() + 2; // skip past matching ')'
                continue;
            }
            // For all other identifiers (including `feature`, `testing_only`,
            // `cfg`, `unix`), keep scanning — they don't gate test code.
            continue;
        }
        i += 1;
    }
    false
}

/// Given a string that starts with `(`, return the slice between the opening
/// paren and the matching closing paren, respecting nested parens and string
/// literals. Returns `None` if no balanced match exists.
pub(super) fn balanced_parens(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.first().copied() != Some(b'(') {
        return None;
    }
    let mut depth: usize = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                #[expect(
                    clippy::string_slice,
                    reason = "byte 0 is the ASCII '(' checked on entry and i sits on an ASCII ')'"
                )]
                return Some(&s[1..i]);
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// `source` parsed as `file` for a run that reads test code.
    fn with_tests(source: &str, file: &'static str) -> SourceFile<'static, Rust> {
        SourceFile::parse(Path::new(file), source, Rust, true)
    }

    #[test]
    fn pass_when_no_unwrap() {
        let source = r#"
fn main() -> anyhow::Result<()> {
    let config = load_config()?;
    let data = fetch_data()?;
    Ok(())
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/main.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn fail_when_unwrap_present() {
        let source = r#"
fn main() {
    let config = load_config().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/main.rs"));
        assert!(matches!(status, AuditStatus::Fail(_)));
        if let AuditStatus::Fail(evidence) = &status {
            assert!(evidence.contains("unwrap"));
            assert!(evidence.contains("src/main.rs"));
        }
    }

    #[test]
    fn fail_counts_multiple_unwraps() {
        let source = r#"
fn main() {
    let a = foo().unwrap();
    let b = bar().unwrap();
    let c = baz().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 3);
        } else {
            panic!("Expected Fail");
        }
    }

    #[test]
    fn ignores_unwrap_in_comments() {
        let source = r#"
fn main() -> anyhow::Result<()> {
    // load_config().unwrap()
    let config = load_config()?;
    Ok(())
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/main.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn ignores_unwrap_in_strings() {
        let source = r#"
fn main() -> anyhow::Result<()> {
    eprintln!("do not call .unwrap() in production");
    Ok(())
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/main.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn exempts_inline_cfg_test_mod_and_helpers() {
        // One unwrap outside a test gate + three inside `#[cfg(test)] mod tests`
        // + one inside `#[cfg(test)] fn helper()`. Default audit flags only the
        // outside one; `--include-tests` flags all five.
        let source = r#"
fn run() {
    let v = compute().unwrap();
}

#[cfg(test)]
mod tests {
    fn a() { foo().unwrap(); }
    fn b() { bar().unwrap(); }
    fn c() { baz().unwrap(); }
}

#[cfg(test)]
fn helper() {
    qux().unwrap();
}
"#;
        let default_status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &default_status {
            assert_eq!(
                evidence.lines().count(),
                1,
                "default should flag only the production-code unwrap: {evidence}"
            );
            assert!(evidence.contains("compute().unwrap()"));
        } else {
            panic!("expected Fail with one line, got {default_status:?}");
        }

        let include_status = audit_unwrap(&with_tests(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &include_status {
            assert_eq!(
                evidence.lines().count(),
                5,
                "--include-tests should flag every unwrap: {evidence}"
            );
        } else {
            panic!("expected Fail with five lines, got {include_status:?}");
        }
    }

    #[test]
    fn exempts_nested_cfg_test_mods() {
        let source = r#"
#[cfg(test)]
mod outer {
    #[cfg(test)]
    mod inner {
        fn t() { foo().unwrap(); }
    }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn cfg_test_use_does_not_gate_following_items() {
        // `#[cfg(test)] use foo::bar;` is a use statement; only items gate.
        // The `.unwrap()` below sits in production code and must flag.
        let source = r#"
#[cfg(test)]
use foo::bar;

fn run() {
    bar().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("bar().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn exempts_cfg_any_test_feature() {
        let source = r#"
#[cfg(any(test, feature = "x"))]
mod tests {
    fn t() { foo().unwrap(); }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn exempts_cfg_all_test_unix() {
        let source = r#"
#[cfg(all(test, unix))]
mod tests {
    fn t() { foo().unwrap(); }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn feature_named_test_string_does_not_gate() {
        // `feature = "test"` is a feature-name literal, not the test cfg flag.
        // The unwrap inside must still flag.
        let source = r#"
#[cfg(feature = "test")]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn similarly_named_cfg_identifiers_do_not_gate() {
        // `test_helper` is its own identifier; only a bare `test` gates.
        let source = r#"
#[cfg(test_helper)]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_unix_does_not_gate_unwrap() {
        let source = r#"
#[cfg(unix)]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_test_impl_block_gates_unwrap() {
        let source = r#"
struct S;

#[cfg(test)]
impl S {
    fn t(&self) {
        foo().unwrap();
    }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn cfg_not_test_does_not_exempt_production_unwrap() {
        // Regression guard for the PR #77 polarity bug: `cfg(not(test))`
        // gates *production-only* code (compiled when NOT testing) and must
        // NOT be treated as cfg(test). The unwrap below is production and
        // must flag.
        let source = r#"
#[cfg(not(test))]
fn production_only() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_any_not_test_unix_does_not_exempt() {
        // `any(not(test), unix)` compiles in (production AND any platform)
        // OR (any compilation AND unix). Either way the item compiles in
        // production builds — the unwrap is production code.
        let source = r#"
#[cfg(any(not(test), unix))]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_all_not_test_feature_does_not_exempt() {
        // `all(not(test), feature = "x")` is production-only under feature
        // `x`. The unwrap is production code.
        let source = r#"
#[cfg(all(not(test), feature = "x"))]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_any_test_or_not_feature_still_exempts() {
        // Polarity fix must not break the positive case: `any(test, ...)`
        // still has a bare `test` predicate at even parity. The unwrap is
        // gated.
        let source = r#"
#[cfg(any(test, not(feature = "real")))]
mod tests {
    fn t() { foo().unwrap(); }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn cfg_attr_test_does_not_exempt() {
        // `cfg_attr(test, ...)` applies the inner attributes conditionally;
        // the item itself compiles unconditionally. The walk must NOT treat
        // `cfg_attr` as a gate. The unwrap is production code.
        let source = r#"
#[cfg_attr(test, allow(unused))]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn inner_attribute_one_shot_consumes_on_use_not_fn() {
        // Pins the intentional one-shot semantics for inner attributes:
        // `#![cfg(test)]` followed by `use foo;` and then `fn production`
        // gates only the `use` (which is not item-like) — the `fn` slips
        // through. This is *not* canonical Rust semantics; the walker is
        // deliberately one-shot for both outer and inner attributes and
        // accepts the asymmetry. See the comment block at the top of
        // `walk` for the rationale.
        let source = r#"
#![cfg(test)]
use foo;

fn production() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn mod_tests_without_gate_does_not_exempt() {
        // A module *named* `tests` without a `#[cfg(test)]` gate is
        // production code; the walker uses the gate, not the name. The
        // unwrap inside must flag.
        let source = r#"
mod tests {
    fn helper() {
        foo().unwrap();
    }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn cfg_not_not_test_does_exempt() {
        // `not(not(test))` is semantically equivalent to `test` (even
        // parity restored). The polarity tracker must recognize this. The
        // unwrap inside is test code and must NOT flag.
        let source = r#"
#[cfg(not(not(test)))]
mod tests {
    fn t() { foo().unwrap(); }
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(status, AuditStatus::Pass);
    }

    #[test]
    fn cfg_not_any_test_does_not_exempt() {
        // `not(any(test))` is semantically equivalent to `not(test)` —
        // production-only. The unwrap inside is production code.
        let source = r#"
#[cfg(not(any(test)))]
fn x() {
    foo().unwrap();
}
"#;
        let status = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &status {
            assert_eq!(evidence.lines().count(), 1);
            assert!(evidence.contains("foo().unwrap()"));
        } else {
            panic!("expected Fail, got {status:?}");
        }
    }

    #[test]
    fn include_tests_flag_disables_exemption() {
        // Regression guard for U1's contract: every cfg(test)-gated unwrap
        // re-emerges when --include-tests is on.
        let source = r#"
#[cfg(test)]
mod tests {
    fn a() { foo().unwrap(); }
    fn b() { bar().unwrap(); }
}

#[cfg(test)]
fn helper() {
    baz().unwrap();
}
"#;
        let default = audit_unwrap(&pass::rust(source, "src/lib.rs"));
        assert_eq!(default, AuditStatus::Pass);

        let included = audit_unwrap(&with_tests(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &included {
            assert_eq!(evidence.lines().count(), 3);
        } else {
            panic!("expected Fail with --include-tests, got {included:?}");
        }
    }

    /// Single evidence line for a source expected to produce exactly one finding.
    fn sole_evidence(source: &str, file: &'static str, include_cfg_test: bool) -> String {
        let parsed = if include_cfg_test {
            with_tests(source, file)
        } else {
            pass::rust(source, file)
        };
        match audit_unwrap(&parsed) {
            AuditStatus::Fail(evidence) => {
                assert_eq!(
                    evidence.lines().count(),
                    1,
                    "expected exactly one finding, got:\n{evidence}"
                );
                evidence
            }
            other => panic!("expected Fail, got {other:?}"),
        }
    }

    #[test]
    fn reports_unwrap_in_macro_argument() {
        let source = r#"
fn render(f: &mut Formatter, v: Option<u8>) -> fmt::Result {
    write!(f, "{}", v.unwrap())?;
}
"#;
        assert_eq!(
            sole_evidence(source, "src/render.rs", false),
            "src/render.rs:3:21 — v.unwrap()"
        );
    }

    #[test]
    fn reports_unwrap_in_item_position_macro_interior() {
        let source = r#"
lazy_static! {
    static ref RE: Regex = Regex::new("x").unwrap();
}
"#;
        assert_eq!(
            sole_evidence(source, "src/re.rs", false),
            r#"src/re.rs:3:28 — Regex::new("x").unwrap()"#
        );
    }

    #[test]
    fn macro_interior_column_matches_a_plain_call_after_a_newline() {
        // The interior's start column applies only to its first line. A call
        // after the interior's first newline carries the column it would have
        // outside a macro, which is what this pins: the two sources put the
        // same call at the same indentation, one wrapped and one bare.
        let wrapped = r#"
fn render() {
    write!(
        f,
        v.unwrap(),
    )?;
}
"#;
        let bare = r#"
fn render() {
    let a = 1;
    let b = 2;
        v.unwrap();
}
"#;
        assert_eq!(
            sole_evidence(wrapped, "src/render.rs", false),
            "src/render.rs:5:9 — v.unwrap()"
        );
        assert_eq!(
            sole_evidence(bare, "src/render.rs", false),
            "src/render.rs:5:9 — v.unwrap()"
        );
    }

    #[test]
    fn macro_interior_column_is_offset_on_the_interiors_first_line() {
        // A call on the interior's first line does take the interior's start
        // column. Asserting the line alone would pass with the two column rules
        // inverted.
        let source = r#"
fn render() {
    write!(f, v.unwrap())?;
}
"#;
        assert_eq!(
            sole_evidence(source, "src/render.rs", false),
            "src/render.rs:3:15 — v.unwrap()"
        );
    }

    #[test]
    fn nested_macro_interiors_report_one_finding() {
        let source = r#"
fn render() {
    write!(f, "{}", format!("{}", v.unwrap()))?;
}
"#;
        assert_eq!(
            sole_evidence(source, "src/render.rs", false),
            "src/render.rs:3:35 — v.unwrap()"
        );
    }

    #[test]
    fn ignores_macro_rules_fragment_and_arm() {
        // No call expression with this text exists in the source: tree-sitter
        // models the macro body as flat tokens, and `$x` is a metavariable.
        let source = r#"
macro_rules! unwrap_or_bail {
    ($x:expr) => {
        $x.unwrap()
    };
}

fn main() {}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
    }

    #[test]
    fn sibling_method_names_in_a_macro_argument_are_not_reported() {
        // The method-name boundary is pinned rather than incidental: each of
        // these shares a prefix or a shape with the matched call and none of
        // them panics the way `.unwrap()` does.
        let source = r#"
fn main() {
    println!("{}", v.unwrap_or(0));
    println!("{}", v.unwrap_or_else(f));
    println!("{}", r.unwrap_err());
    println!("{}", v.expect("m"));
    println!("{}", v.unwrap);
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/main.rs")),
            AuditStatus::Pass
        );
    }

    #[test]
    fn a_raw_string_in_a_macro_argument_is_not_reported() {
        let source = r##"
fn main() {
    println!("{}", r#"call .unwrap() here"#);
}
"##;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/main.rs")),
            AuditStatus::Pass
        );
    }

    #[test]
    fn a_comment_inside_a_macro_interior_is_not_reported() {
        let source = r#"
fn main() {
    println!(
        // never call foo().unwrap() here
        "{}",
        1
    );
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/main.rs")),
            AuditStatus::Pass
        );
    }

    #[test]
    fn a_string_literal_nested_in_a_test_macro_argument_is_not_reported() {
        // This audit's own test module asserts on evidence text in exactly this
        // shape, so `--include-tests` over this repository is the live case.
        let source = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn t() {
        assert!(evidence.contains("foo().unwrap()"));
    }
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        assert_eq!(
            audit_unwrap(&with_tests(source, "src/lib.rs")),
            AuditStatus::Pass
        );
    }

    #[test]
    fn exempts_a_macro_argument_inside_a_cfg_test_mod() {
        let source = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn t() {
        assert_eq!(v.unwrap(), 1);
    }
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        assert_eq!(
            sole_evidence(source, "src/lib.rs", true),
            "src/lib.rs:6:20 — v.unwrap()"
        );
    }

    #[test]
    fn exempts_a_cfg_test_gated_item_position_macro_invocation() {
        // A macro in item position is an item, so the gate's taxonomy has to
        // cover `macro_invocation` for its body to inherit the exemption.
        let source = r#"
#[cfg(test)]
thread_local! {
    static PROBE: u8 = load().unwrap();
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        assert_eq!(
            sole_evidence(source, "src/lib.rs", true),
            "src/lib.rs:4:24 — load().unwrap()"
        );
    }

    #[test]
    fn a_comment_between_cfg_test_and_its_item_does_not_clear_the_gate() {
        // A doc comment on a test-only item is idiomatic, and the gate fires on
        // the next sibling, so a comment sibling must be stepped over rather
        // than consume it.
        let source = r#"
#[cfg(test)]
// a note
mod a {
    fn h(v: Option<u8>) { let _ = v.unwrap(); }
}

#[cfg(test)]
/// A doc comment.
thread_local! {
    static PROBE: u8 = load().unwrap();
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        let included = audit_unwrap(&with_tests(source, "src/lib.rs"));
        if let AuditStatus::Fail(evidence) = &included {
            assert_eq!(evidence.lines().count(), 2, "got:\n{evidence}");
        } else {
            panic!("expected Fail with --include-tests, got {included:?}");
        }
    }

    #[test]
    fn a_cfg_test_attribute_inside_a_macro_interior_gates_it() {
        // The walker's gate stops at the token tree, so an attribute written
        // inside the interior has to be read there.
        let source = r#"
thread_local! {
    #[cfg(test)]
    static PROBE: u8 = load().unwrap();
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        assert_eq!(
            sole_evidence(source, "src/lib.rs", true),
            "src/lib.rs:4:24 — load().unwrap()"
        );
    }

    #[test]
    fn a_cfg_if_test_branch_inside_a_macro_interior_gates_it() {
        // `cfg_if!` recovers its attribute as an error plus an array rather
        // than an `attribute_item`, which is why the gate is read from the
        // interior's text.
        let source = r#"
cfg_if! {
    if #[cfg(test)] {
        static PROBE: u8 = load().unwrap();
    } else {
        static REAL: u8 = load2().unwrap();
    }
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/lib.rs")),
            AuditStatus::Pass
        );
        let included = audit_unwrap(&with_tests(source, "src/lib.rs"));
        assert!(matches!(included, AuditStatus::Fail(_)));
    }

    #[test]
    fn cfg_not_test_inside_a_macro_interior_still_reports() {
        // Polarity crosses the boundary unchanged: a production-only branch is
        // not test code.
        let source = r#"
thread_local! {
    #[cfg(not(test))]
    static REAL: u8 = load().unwrap();
}
"#;
        assert_eq!(
            sole_evidence(source, "src/lib.rs", false),
            "src/lib.rs:4:23 — load().unwrap()"
        );
    }

    #[test]
    fn cfg_not_test_gated_macro_interior_still_reports() {
        // The existing polarity rule reaches interiors too: a production-only
        // item is not test code.
        let source = r#"
#[cfg(not(test))]
thread_local! {
    static PROBE: u8 = load().unwrap();
}
"#;
        assert_eq!(
            sole_evidence(source, "src/lib.rs", false),
            "src/lib.rs:4:24 — load().unwrap()"
        );
    }

    #[test]
    fn ignores_macro_interior_without_a_call() {
        let source = r#"
fn main() {
    println!("plain text");
}
"#;
        assert_eq!(
            audit_unwrap(&pass::rust(source, "src/main.rs")),
            AuditStatus::Pass
        );
    }

    /// A per-process scratch directory for a `Project::discover` fixture.
    fn temp_project_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("anc-unwrap-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test dir");
        dir
    }

    #[test]
    fn a_macro_interior_finding_carries_the_audits_own_confidence() {
        // Confidence is one constant set at the single construction site in
        // `run()`, and `SourceLocation` carries none, so macro position has no
        // per-finding dimension to lower.
        let audit = UnwrapAudit;
        let dir = temp_project_dir("conf");
        std::fs::create_dir_all(dir.join("src")).expect("create src dir");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .expect("write test Cargo.toml");
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() {\n    println!(\"{}\", v.unwrap());\n}\n",
        )
        .expect("write test main.rs");
        let project = Project::discover(&dir).expect("discover test project");
        let result = audit.run(&project).expect("run audit");

        assert!(
            matches!(result.status, AuditStatus::Fail(_)),
            "the macro-interior call should be reported, got {:?}",
            result.status
        );
        assert_eq!(result.confidence, Confidence::High);
    }

    #[test]
    fn applicable_for_rust() {
        let audit = UnwrapAudit;
        let dir = temp_project_dir("test");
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
        let audit = UnwrapAudit;
        let dir = temp_project_dir("py");
        std::fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname = \"test\"\nversion = \"0.1.0\"\n",
        )
        .expect("write test pyproject.toml");
        let project = Project::discover(&dir).expect("discover test project");
        assert!(!audit.applicable(&project));
    }

    #[test]
    fn not_applicable_for_none() {
        let audit = UnwrapAudit;
        let dir = temp_project_dir("none");
        let project = Project::discover(&dir).expect("discover test project");
        assert!(!audit.applicable(&project));
    }
}
