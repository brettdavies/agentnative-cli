//! Parity of the scorecard mirror and the two-score model with the anc.dev
//! engine: the vendored scoring fixture reproduces its expected scores, a
//! perturbed weight breaks it, every corpus golden round-trips byte for
//! byte through the strict mirror, and the committed JSON Schema describes
//! exactly what the mirror serializes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use agentnative::web_audit::registry::{CHECKS, WebCheckKeyword};
use agentnative::web_audit::score::{self, ScoreConfig, ScoreWeights};
use agentnative::web_audit::scorecard::{
    NaReason, RowAdvisory, ScorecardStatus, WebScorecard, to_wire_json,
};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn keyword(s: &str) -> WebCheckKeyword {
    match s {
        "must" => WebCheckKeyword::Must,
        "should" => WebCheckKeyword::Should,
        "may" => WebCheckKeyword::May,
        other => panic!("fixture keyword {other}"),
    }
}

fn status(s: &str) -> ScorecardStatus {
    serde_json::from_value(Value::String(s.to_string())).unwrap_or_else(|e| panic!("{s}: {e}"))
}

struct Fixture {
    name: String,
    config: ScoreConfig,
    universe: Vec<WebCheckKeyword>,
    rows: Vec<(WebCheckKeyword, ScorecardStatus)>,
    expected: (u32, u32),
}

/// Every case in the vendored fixture, each under the fixture's shared
/// scoring config.
fn parity_cases() -> Vec<Fixture> {
    let raw: Value = serde_json::from_str(
        &fs::read_to_string(fixtures().join("web-audit-contract/score-parity.json")).unwrap(),
    )
    .unwrap();
    let w = &raw["weights"];
    let config = ScoreConfig {
        weights: ScoreWeights {
            must: w["must"].as_f64().unwrap(),
            should: w["should"].as_f64().unwrap(),
            may: w["may"].as_f64().unwrap(),
        },
        broken_factor: raw["broken_factor"].as_f64().unwrap(),
        noncompliant_credit: raw["noncompliant_credit"].as_f64().unwrap(),
    };
    raw["cases"]
        .as_array()
        .expect("the fixture's cases[]")
        .iter()
        .map(|case| Fixture {
            name: case["name"].as_str().unwrap().to_string(),
            config,
            universe: case["universe_tiers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| keyword(v.as_str().unwrap()))
                .collect(),
            rows: case["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| {
                    (
                        keyword(pair[0].as_str().unwrap()),
                        status(pair[1].as_str().unwrap()),
                    )
                })
                .collect(),
            expected: (
                case["expected"]["relative"].as_u64().unwrap() as u32,
                case["expected"]["global"].as_u64().unwrap() as u32,
            ),
        })
        .collect()
}

fn scores(f: &Fixture, config: &ScoreConfig) -> (u32, u32) {
    let universe: f64 = f
        .universe
        .iter()
        .map(|k| config.weights.for_keyword(*k))
        .sum();
    let scored = score::score_web_audit(f.rows.iter().copied(), universe, config);
    (scored.relative, scored.global)
}

#[test]
fn the_vendored_parity_fixture_reproduces_its_expected_scores() {
    let cases = parity_cases();
    assert!(!cases.is_empty());
    for f in &cases {
        assert_eq!(scores(f, &f.config), f.expected, "case {:?}", f.name);
    }
    assert!(
        cases.iter().any(|f| f.expected.1 == 100),
        "one case earns past its universe, so global must cap at 100"
    );
}

#[test]
fn a_perturbed_weight_fails_the_fixture() {
    let f = parity_cases()
        .into_iter()
        .find(|f| f.expected.1 < 100)
        .expect("an uncapped case");
    let perturbed = ScoreConfig {
        weights: ScoreWeights {
            must: f.config.weights.must + 1.0,
            ..f.config.weights
        },
        ..f.config
    };
    assert_ne!(scores(&f, &perturbed), f.expected);
}

#[test]
fn an_unknown_status_string_fails_to_deserialize_naming_the_value() {
    let err = serde_json::from_value::<ScorecardStatus>(Value::String("warn".into())).unwrap_err();
    assert!(err.to_string().contains("warn"), "{err}");
    let err = serde_json::from_value::<NaReason>(Value::String("because".into())).unwrap_err();
    assert!(err.to_string().contains("because"), "{err}");
}

#[test]
fn an_unknown_field_fails_to_deserialize_naming_the_field() {
    let golden = first_golden();
    let mut doc: Value = serde_json::from_str(&golden).unwrap();
    doc["results"][0]["remediation"] = Value::String("x".into());
    let err = serde_json::from_value::<WebScorecard>(doc).unwrap_err();
    assert!(err.to_string().contains("remediation"), "{err}");
    let mut doc: Value = serde_json::from_str(&golden).unwrap();
    doc["score"]["relative"] = Value::from(12.5);
    let err = serde_json::from_value::<WebScorecard>(doc).unwrap_err();
    assert!(err.to_string().contains("12.5"), "{err}");
}

fn golden_paths() -> Vec<PathBuf> {
    let dir = fixtures().join("web-audit-contract/conformance/scenarios");
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path().join("scorecard.json"))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    assert!(
        paths.len() > 50,
        "the corpus has {} scorecards",
        paths.len()
    );
    paths
}

fn golden_scorecard(scenario: &str) -> WebScorecard {
    let path = fixtures()
        .join("web-audit-contract/conformance/scenarios")
        .join(scenario)
        .join("scorecard.json");
    serde_json::from_str(&fs::read_to_string(&path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn first_golden() -> String {
    golden_paths()
        .into_iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .find(|text| !text.starts_with("{\n  \"unreachable\""))
        .expect("a scorecard golden")
}

#[test]
fn every_corpus_golden_round_trips_byte_for_byte() {
    let mut compared = 0;
    for path in golden_paths() {
        let text = fs::read_to_string(&path).unwrap();
        if text.starts_with("{\n  \"unreachable\"") {
            continue;
        }
        let scorecard: WebScorecard =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let ours = to_wire_json(&scorecard);
        assert!(
            ours == text,
            "{} differs:\n{}",
            path.display(),
            first_difference(&text, &ours)
        );
        let parsed: Value = serde_json::from_str(&ours).unwrap();
        assert_integers_only(&parsed, &path);
        compared += 1;
    }
    assert!(compared > 50, "compared {compared} goldens");
}

/// Every number in a scorecard is an integer; a float anywhere is a mirror
/// that has drifted from the site's integer-only contract.
fn assert_integers_only(value: &Value, path: &Path) {
    match value {
        Value::Number(n) => assert!(
            n.is_u64() || n.is_i64(),
            "{}: non-integer {n}",
            path.display()
        ),
        Value::Array(items) => items.iter().for_each(|v| assert_integers_only(v, path)),
        Value::Object(map) => map.values().for_each(|v| assert_integers_only(v, path)),
        _ => {}
    }
}

fn first_difference(expected: &str, actual: &str) -> String {
    for (index, (e, a)) in expected.lines().zip(actual.lines()).enumerate() {
        if e != a {
            let line = index + 1;
            return format!("line {line}\n  expected: {e}\n  actual:   {a}");
        }
    }
    format!(
        "lengths differ: expected {} lines, actual {}",
        expected.lines().count(),
        actual.lines().count()
    )
}

/// The keys a struct serializes, from the first golden.
fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn the_committed_schema_describes_exactly_what_the_mirror_serializes() {
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/web-scorecard.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let scorecard: WebScorecard = serde_json::from_str(&first_golden()).unwrap();
    let emitted: Value = serde_json::to_value(&scorecard).unwrap();

    let required: BTreeSet<String> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().into())
        .collect();
    assert_eq!(
        keys(&emitted),
        required,
        "every top-level field but site_hosts and declared_hosts_omitted is required"
    );
    let mut folded = golden_scorecard("pair-apex-folds-to-www");
    folded.declared_hosts_omitted = Some(1);
    assert_eq!(
        keys(&serde_json::to_value(&folded).unwrap()),
        keys(&schema["properties"]),
        "a folded scorecard carries every field the schema lists"
    );
    assert_eq!(schema["additionalProperties"], Value::Bool(false));

    let row_schema = &schema["$defs"]["ResultRow"];
    let row_required: BTreeSet<String> = row_schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().into())
        .collect();
    let row_properties = keys(&row_schema["properties"]);
    for row in emitted["results"].as_array().unwrap() {
        let row_keys = keys(row);
        assert!(
            row_required.is_subset(&row_keys),
            "row lacks a required key: {row}"
        );
        assert!(
            row_keys.is_subset(&row_properties),
            "row carries an undescribed key: {row}"
        );
    }
    let statuses: BTreeSet<String> = ScorecardStatus::ALL
        .iter()
        .map(|s| s.as_str().to_string())
        .collect();
    let schema_statuses: BTreeSet<String> = row_schema["properties"]["status"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().into())
        .collect();
    assert_eq!(statuses, schema_statuses);

    for (def, sample) in [
        ("StatusTally", &emitted["summary"]),
        ("CoverageSummary", &emitted["coverage_summary"]),
        ("Score", &emitted["score"]),
        ("ToolIdentity", &emitted["tool"]),
        ("CategoryRollup", &emitted["categories"][0]),
    ] {
        assert_eq!(
            keys(sample),
            keys(&schema["$defs"][def]["properties"]),
            "{def}"
        );
    }
}

/// The site's `NA_REASONS` (`src/shared/web-audit-findings.ts`) at the pin.
const SITE_NA_REASONS: [&str; 9] = [
    "antecedent-unmet",
    "optional-absent",
    "posture-consistent",
    "follow-disabled",
    "reciprocity-refused",
    "declared-host-unreachable",
    "declared-host-blocked",
    "declared-host-budget-exceeded",
    "auth-required",
];

#[test]
fn the_schema_and_the_mirror_carry_every_na_reason_the_site_emits() {
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/web-scorecard.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let site: BTreeSet<&str> = SITE_NA_REASONS.into_iter().collect();
    for def in ["ResultRow", "RowHost"] {
        let listed: BTreeSet<&str> = schema["$defs"][def]["properties"]["na_reason"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(listed, site, "{def}");
    }
    for reason in SITE_NA_REASONS {
        let parsed: NaReason = serde_json::from_value(Value::String(reason.into()))
            .unwrap_or_else(|e| panic!("{reason}: {e}"));
        assert_eq!(serde_json::to_value(parsed).unwrap(), reason);
    }
}

#[test]
fn keywords_and_tiers_serialize_under_their_registry_spelling() {
    assert_eq!(serde_json::to_value(WebCheckKeyword::Must).unwrap(), "must");
    assert_eq!(
        serde_json::to_value(CHECKS[0].tier).unwrap(),
        CHECKS[0].tier.as_str()
    );
    assert_eq!(serde_json::to_value(ScorecardStatus::NA).unwrap(), "n_a");
    assert_eq!(
        serde_json::to_value(NaReason::PostureConsistent).unwrap(),
        "posture-consistent"
    );
}

/// Every advisory the mirror can emit. The match is exhaustive, so a new
/// variant stops this file compiling until it is listed here.
fn every_advisory() -> [RowAdvisory; 2] {
    let all = [RowAdvisory::Superseded, RowAdvisory::RepresentativeQueries];
    for advisory in all {
        match advisory {
            RowAdvisory::Superseded | RowAdvisory::RepresentativeQueries => {}
        }
    }
    all
}

#[test]
fn the_schema_advisory_enum_is_the_set_the_mirror_serializes() {
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/web-scorecard.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let listed: BTreeSet<String> = schema["$defs"]["ResultRow"]["properties"]["advisory"]["enum"]
        .as_array()
        .expect("the schema's advisory enum")
        .iter()
        .map(|v| v.as_str().expect("an advisory name").to_string())
        .collect();
    let serialized: BTreeSet<String> = every_advisory()
        .into_iter()
        .map(|a| {
            serde_json::to_value(a)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(listed, serialized);
}
