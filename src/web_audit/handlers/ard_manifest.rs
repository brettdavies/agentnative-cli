//! The `ard-manifest` handler, a mirror of the site's
//! `handlers/ard-manifest.ts`: it scores the ARD manifest discovery kept for
//! it, with no request of its own. An answer other than 200 is classified
//! the way an `http` check expecting 200 would classify it, so a 404 at both
//! locations is absent. A 200 that is not a JSON object reads broken, and so
//! does a manifest that falls short of the ARD entry schema: its required
//! fields, at the top level and in each entry, with the JSON types the
//! schema gives; an identifier that is not an ARD URN; or an entry that
//! carries other than exactly one of the locator fields. A broken manifest
//! at the current location stays broken when the legacy location holds a
//! valid one, and the evidence names that one. A valid manifest passes, with
//! the superseded advisory when it was read at the legacy location, else
//! with the representative-queries advisory when an entry carries a number
//! of `representativeQueries` outside the bounds the check names. The field
//! lists arrive in `with`, read from the vendored schema at build, and the
//! identifier pattern is the build's translation of the schema's.

use regex::Regex;
use serde_json::{Value, json};
use url::Url;

use super::assert::{ExpectBlock, compiled};
use super::http::classify_miss;
use super::json_fields::{FieldRule, field_problems, field_rules};
use super::shared::item;
use crate::web_audit::engine::discovery_documents::{
    JsonObject, RetainedDocument, parse_json_object,
};
use crate::web_audit::engine::{HandlerContext, ProbeOutcome, ProbeStatus};
use crate::web_audit::fetch::body::DOCUMENT_MAX_BODY_BYTES;
use crate::web_audit::registry::WebCheck;
use crate::web_audit::scorecard::RowAdvisory;

const ENTRIES: &str = "entries";
const IDENTIFIER: &str = "identifier";
const QUERIES: &str = "representativeQueries";
const IDENTIFIER_PATTERN: &str = "identifier_pattern";

// A manifest within the read cap can hold tens of thousands of entries, and
// the row's evidence is stored and served on every surface, so it names the
// first few problems and counts the rest.
const EVIDENCE_PROBLEM_LIMIT: usize = 5;

/// A field of which an entry carries exactly one, with the format its value
/// takes when the schema names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatorRule {
    /// The field and its JSON types.
    pub rule: FieldRule,
    /// `uri` when the schema gives the field that format.
    pub format: Option<String>,
}

/// The bounds on an entry's `representativeQueries`, inclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueryBounds {
    /// Fewest recommended.
    pub min: u64,
    /// Most recommended.
    pub max: u64,
}

/// The `with` block of the `ard` check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArdManifestWith {
    /// The retained-document key the manifest was kept under.
    pub retained: String,
    /// The fields a manifest's top level must carry.
    pub manifest_required: Vec<FieldRule>,
    /// The fields each entry must carry.
    pub entry_required: Vec<FieldRule>,
    /// The fields of which each entry carries exactly one.
    pub locators: Vec<LocatorRule>,
    /// How many `representativeQueries` an entry should carry.
    pub representative_queries: QueryBounds,
}

impl ArdManifestWith {
    /// Read a check's `with` JSON, whose shape the build validated.
    pub fn parse(with_json: &str) -> ArdManifestWith {
        let with: Value = serde_json::from_str(with_json).unwrap_or_default();
        let bound = |key: &str| {
            with.get("representative_queries")
                .and_then(|b| b.get(key))
                .and_then(Value::as_u64)
                .unwrap_or_default()
        };
        let locators = with.get("locators").and_then(Value::as_array);
        ArdManifestWith {
            retained: with
                .get("retained")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            manifest_required: field_rules(&with, "manifest_required"),
            entry_required: field_rules(&with, "entry_required"),
            locators: locators
                .into_iter()
                .flatten()
                .filter_map(|l| {
                    Some(LocatorRule {
                        rule: FieldRule::parse(l)?,
                        format: l.get("format").and_then(Value::as_str).map(str::to_string),
                    })
                })
                .collect(),
            representative_queries: QueryBounds {
                min: bound("min"),
                max: bound("max"),
            },
        }
    }
}

fn first_problems(problems: &[String]) -> Vec<String> {
    let mut named: Vec<String> = problems
        .iter()
        .take(EVIDENCE_PROBLEM_LIMIT)
        .cloned()
        .collect();
    if problems.len() > EVIDENCE_PROBLEM_LIMIT {
        named.push(format!(
            "and {} more",
            problems.len() - EVIDENCE_PROBLEM_LIMIT
        ));
    }
    named
}

/// RFC 3986 absolute URI: a scheme and whatever follows it, which the URL
/// parser accepts.
fn is_absolute_uri(value: &str) -> bool {
    let scheme = value.split_once(':').map(|(scheme, _)| scheme);
    let scheme_ok = scheme.is_some_and(|s| {
        let mut chars = s.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    scheme_ok && Url::parse(value).is_ok()
}

fn locator_problems(entry: &JsonObject, locators: &[LocatorRule], at: &str) -> Vec<String> {
    let present: Vec<&LocatorRule> = locators
        .iter()
        .filter(|l| entry.contains_key(&l.rule.field))
        .collect();
    let names: Vec<&str> = locators.iter().map(|l| l.rule.field.as_str()).collect();
    let [locator] = present.as_slice() else {
        if present.is_empty() {
            return vec![format!(
                "{at}carries neither {}; exactly one is required",
                names.join(" nor ")
            )];
        }
        let both: Vec<&str> = present.iter().map(|l| l.rule.field.as_str()).collect();
        return vec![format!(
            "{at}carries both {}; exactly one is required",
            both.join(" and ")
        )];
    };
    let field = &locator.rule.field;
    let value = &entry[field];
    if !locator.rule.fits(value) {
        return vec![format!(
            "{at}{field} is not {}",
            locator.rule.types.join(" or ")
        )];
    }
    if locator.format.as_deref() == Some("uri")
        && let Some(uri) = value.as_str()
        && !is_absolute_uri(uri)
    {
        return vec![format!("{at}{field} is not an absolute URI")];
    }
    Vec::new()
}

/// Every way `manifest` falls short of the ARD entry schema's requirements.
pub fn ard_manifest_problems(
    manifest: &JsonObject,
    w: &ArdManifestWith,
    identifier: &Regex,
) -> Vec<String> {
    let mut problems = field_problems(manifest, &w.manifest_required, "");
    let Some(entries) = manifest.get(ENTRIES).and_then(Value::as_array) else {
        return problems;
    };
    for (i, entry) in entries.iter().enumerate() {
        let at = format!("{ENTRIES}[{i}] ");
        let Some(entry) = entry.as_object() else {
            problems.push(format!("{at}is not an object"));
            continue;
        };
        problems.extend(field_problems(entry, &w.entry_required, &at));
        if let Some(id) = entry.get(IDENTIFIER).and_then(Value::as_str)
            && !identifier.is_match(id)
        {
            problems.push(format!(
                "{at}{IDENTIFIER} is not an ARD URN (urn:air:<publisher>:<name>)"
            ));
        }
        problems.extend(locator_problems(entry, &w.locators, &at));
    }
    problems
}

/// Each entry whose `representativeQueries` are missing, not strings, or
/// outside `bounds`, as a note.
pub fn representative_query_notes(manifest: &JsonObject, bounds: QueryBounds) -> Vec<String> {
    let entries = manifest.get(ENTRIES).and_then(Value::as_array);
    let range = format!("{} to {}", bounds.min, bounds.max);
    entries
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, entry)| {
            let entry = entry.as_object()?;
            let at = format!("{ENTRIES}[{i}] ");
            let Some(queries) = entry.get(QUERIES) else {
                return Some(format!("{at}carries no {QUERIES}; {range} are recommended"));
            };
            let Some(queries) = queries
                .as_array()
                .filter(|q| q.iter().all(Value::is_string))
            else {
                return Some(format!("{at}{QUERIES} is not an array of strings"));
            };
            let count = queries.len() as u64;
            (count < bounds.min || count > bounds.max).then(|| {
                format!(
                    "{at}carries {} {QUERIES}; {range} are recommended",
                    queries.len()
                )
            })
        })
        .collect()
}

/// A note naming the legacy location when it holds a valid manifest beside
/// a broken one at the current location.
fn valid_legacy_note(
    doc: &RetainedDocument,
    w: &ArdManifestWith,
    identifier: &Regex,
) -> Vec<String> {
    let Some(legacy) = doc.alternate.as_ref() else {
        return Vec::new();
    };
    if legacy.response.status != Some(200) {
        return Vec::new();
    }
    match parse_json_object(&legacy.response) {
        Some(manifest) if ard_manifest_problems(&manifest, w, identifier).is_empty() => {
            vec![format!(
                "a valid manifest is published at the legacy location {}",
                legacy.url
            )]
        }
        _ => Vec::new(),
    }
}

/// Score the ARD manifest discovery kept.
pub fn run_ard_manifest(check: &WebCheck, ctx: &HandlerContext) -> ProbeOutcome {
    let w = ArdManifestWith::parse(check.with_json);
    let Some(doc) = ctx.retained_documents.get(w.retained.as_str()) else {
        return ProbeOutcome::new(
            ProbeStatus::Absent,
            vec![item([
                ("retained", json!(w.retained)),
                ("why", json!(["discovery found no ARD manifest"])),
            ])],
        );
    };
    let Some(identifier) = compiled(check, IDENTIFIER_PATTERN) else {
        return ProbeOutcome::new(
            ProbeStatus::Error,
            vec![item([(
                "why",
                json!(["the build compiled no identifier pattern"]),
            )])],
        );
    };
    let mut row = item([
        ("url", json!(doc.url)),
        ("status", json!(doc.response.status)),
        ("retained", json!(w.retained)),
    ]);
    if doc.legacy {
        row.insert("legacy".to_string(), json!(true));
    }
    if let Some(error) = &doc.response.error {
        row.insert("error".to_string(), json!(error));
    }
    if doc.response.status != Some(200) {
        let expect = ExpectBlock {
            status: Some(vec![200]),
            ..ExpectBlock::default()
        };
        let status = classify_miss(&doc.response, &expect, false).status();
        row.insert("ok".to_string(), json!(false));
        row.insert("why".to_string(), json!([]));
        return ProbeOutcome::new(status, vec![row]);
    }
    let Some(manifest) = parse_json_object(&doc.response) else {
        let why = if doc.response.truncated {
            row.insert("truncated".to_string(), json!(true));
            format!(
                "the manifest was cut at the {} KiB read cap",
                DOCUMENT_MAX_BODY_BYTES / 1024
            )
        } else {
            "the manifest is not a JSON object".to_string()
        };
        let mut lines = vec![why];
        lines.extend(valid_legacy_note(doc, &w, identifier));
        row.insert("ok".to_string(), json!(false));
        row.insert("why".to_string(), json!(lines));
        return ProbeOutcome::new(ProbeStatus::Broken, vec![row]);
    };
    let problems = ard_manifest_problems(&manifest, &w, identifier);
    if !problems.is_empty() {
        let mut lines = vec![first_problems(&problems).join("; ")];
        lines.extend(valid_legacy_note(doc, &w, identifier));
        row.insert("ok".to_string(), json!(false));
        row.insert("why".to_string(), json!(lines));
        return ProbeOutcome::new(ProbeStatus::Broken, vec![row]);
    }
    let notes = representative_query_notes(&manifest, w.representative_queries);
    row.insert("ok".to_string(), json!(true));
    row.insert("why".to_string(), json!(first_problems(&notes)));
    let advisory = if doc.legacy {
        Some(RowAdvisory::Superseded)
    } else if !notes.is_empty() {
        Some(RowAdvisory::RepresentativeQueries)
    } else {
        None
    };
    ProbeOutcome {
        advisory,
        ..ProbeOutcome::new(ProbeStatus::Pass, vec![row])
    }
}

/// The row's evidence line: where the manifest was read, and how it falls
/// short or what it lacks.
pub fn ard_manifest_evidence(outcome: &ProbeOutcome) -> String {
    let first = outcome.evidence.first();
    let why: Vec<&str> = first
        .and_then(|f| f.get("why"))
        .and_then(Value::as_array)
        .map(|lines| lines.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let Some(url) = first.and_then(|f| f.get("url")).and_then(Value::as_str) else {
        return why.join("; ");
    };
    let answer = match (
        first.and_then(|f| f.get("error")),
        first.and_then(|f| f.get("status")),
    ) {
        (Some(Value::String(error)), _) => error.clone(),
        (_, Some(Value::Number(n))) => n.to_string(),
        _ => "error".to_string(),
    };
    let read = format!("{url} -> {answer}");
    if why.is_empty() {
        read
    } else {
        format!("{read} ({})", why.join("; "))
    }
}
