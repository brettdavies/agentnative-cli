use serde::Serialize;

/// The result of running a single audit.
///
/// The 7-status taxonomy splits the former `Skip` bucket into three distinct
/// outcomes so the scoring algorithm can tell "tool deliberately did not adopt
/// this" (`OptOut`) from "this audit does not apply to this tool"
/// (`NotApplicable`) from "the linter could not measure" (`Skip`). See plan
/// `docs/plans/2026-05-21-001-feat-scorecard-fairness-taxonomy-plan.md` for
/// the taxonomy rationale and Decision 2a for antecedent propagation.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "status", content = "evidence")]
#[serde(rename_all = "snake_case")]
pub enum AuditStatus {
    Pass,
    Warn(String),
    Fail(String),
    /// Tool clearly has the capability surface but does not ship this feature
    /// (deliberate non-adoption). Excluded from the numerator; whether it
    /// counts in the denominator is the open formula choice deferred to U3.
    OptOut(String),
    /// Conditional antecedent unmet — the requirement does not apply to this
    /// tool. Excluded from both numerator and denominator. Set either by a
    /// verifier directly or by antecedent propagation in the scorecard module.
    NotApplicable(String),
    /// Linter probe limitation: the audit could not measure. Excluded from
    /// both numerator and denominator (preserved for backward compatibility;
    /// pre-0.6 scorecards used this bucket for all of OptOut / NotApplicable
    /// / Skip).
    Skip(String),
    Error(String),
}

impl AuditStatus {
    /// Append `note` to the evidence. `Pass` carries no evidence and is
    /// returned unchanged.
    pub fn with_note(self, note: &str) -> Self {
        let join = |evidence: String| format!("{evidence} {note}");
        match self {
            AuditStatus::Pass => AuditStatus::Pass,
            AuditStatus::Warn(e) => AuditStatus::Warn(join(e)),
            AuditStatus::Fail(e) => AuditStatus::Fail(join(e)),
            AuditStatus::OptOut(e) => AuditStatus::OptOut(join(e)),
            AuditStatus::NotApplicable(e) => AuditStatus::NotApplicable(join(e)),
            AuditStatus::Skip(e) => AuditStatus::Skip(join(e)),
            AuditStatus::Error(e) => AuditStatus::Error(join(e)),
        }
    }
}

/// An audit's status and the opt-in a Pass depended on, if any.
#[derive(Debug, PartialEq)]
pub struct Verdict {
    pub status: AuditStatus,
    pub mitigation: Option<Mitigation>,
}

impl Verdict {
    /// Record a declaration that shaped this verdict: `prose` in a Pass's
    /// evidence, after any prose already there, or `note` at the end of any
    /// other status.
    pub fn crediting(self, prose: String, note: &str) -> Verdict {
        match self.status {
            AuditStatus::Pass => {
                let evidence = match self.mitigation {
                    Some(Mitigation::Config(earlier)) => format!("{earlier}; {prose}"),
                    _ => prose,
                };
                Verdict {
                    status: AuditStatus::Pass,
                    mitigation: Some(Mitigation::Config(evidence)),
                }
            }
            status => Verdict {
                status: status.with_note(note),
                mitigation: self.mitigation,
            },
        }
    }
}

impl From<AuditStatus> for Verdict {
    fn from(status: AuditStatus) -> Self {
        Verdict {
            status,
            mitigation: None,
        }
    }
}

/// How confident an audit is in its verdict. Direct probes (flag parsers,
/// exit-code observation) report `High`; heuristic text inference reports
/// `Medium`; soft cross-signal inference reports `Low`. Consumers use this
/// to weight conflicting signals and surface caveats on the scorecard.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    #[default]
    High,
    Medium,
    #[allow(dead_code)] // Reserved for future inferential audits.
    Low,
}

/// Groups audits by principle or category.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AuditGroup {
    P1,
    P2,
    P3,
    P4,
    P5,
    P6,
    P7,
    P8,
    CodeQuality,
    ProjectStructure,
}

/// Which layer the audit operates in.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum AuditLayer {
    Behavioral,
    Source,
    Project,
}

/// A single audit result with metadata.
///
/// **Per-row emission (schema 0.6+).** A `Audit::run()` produces one
/// probe-level `AuditResult` keyed by `id = audit.id()`. The runner then
/// fans the probe out across every row in `Audit::covers()`, producing one
/// scorecard row per requirement (with `id = row_id`); an audit that covers
/// none produces one row, keyed by its own id. Antecedent propagation runs
/// after fan-out. The per-row result reuses this same struct shape; `id` is
/// then the requirement-row id, or still the audit id for an audit that
/// covers none, and the probe's `audit.id()` is recovered via the `audit_id`
/// field in `scorecard::AuditResultView`.
#[derive(Debug, Clone, Serialize)]
pub struct AuditResult {
    pub id: String,
    pub label: String,
    pub group: AuditGroup,
    pub layer: AuditLayer,
    pub status: AuditStatus,
    /// How much the audit trusts its own verdict. Defaults to `High`; only
    /// heuristic audits downgrade. Additive field; consumers feature-detect.
    #[serde(default)]
    pub confidence: Confidence,
    /// Per-audit transparency carrier: when an audit's Pass depended on a
    /// per-CLI `.anc.toml` setting, the audit populates this so the
    /// scorecard distinguishes a self-declared Pass from an unassisted one.
    /// Surfaces in the row's `evidence` after `pass_evidence`. `None` for
    /// every audit that has no mitigation to declare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mitigation: Option<Mitigation>,
    /// The `.anc.toml` setting that would clear this row's warning, attached
    /// when no config supplied it. `None` for every other row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_hint: Option<ConfigHint>,
    /// Verdicts for requirements in `Audit::covers()` that do not take
    /// `status`, keyed by requirement id, for an audit whose rows can
    /// disagree. Empty for every other audit.
    #[serde(skip)]
    pub row_statuses: Vec<(&'static str, AuditStatus)>,
    /// What a Pass matched, for an audit whose Pass names the subcommands or
    /// flags it found. Surfaces as the row's `evidence`, ahead of any
    /// `mitigation` prose. `None` for every other row; a non-Pass status
    /// carries its evidence in the status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_evidence: Option<String>,
}

/// A ready-to-add `.anc.toml` setting for a warning config could clear.
/// Today's only producer is `p6-standard-names`, for a CLI whose flagged
/// verbs no `[p6] domain_verbs` covered.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ConfigHint {
    /// Where the setting can go: the repository's file first, then the
    /// user-level file when one is configured.
    pub files: Vec<ConfigFile>,
    /// The `[p6] domain_verbs` entries to add: the flagged verbs, in
    /// `--help` order.
    pub domain_verbs: Vec<String>,
    /// The README section on where anc looks for `.anc.toml`.
    pub docs: String,
}

/// A file a [`ConfigHint`] setting can go in.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ConfigFile {
    /// The file, named the way evidence names files: `.anc.toml` at a
    /// repository root, `~/.anc.toml`, or `$AGENTNATIVE_HOME_CONFIG`. Never
    /// an absolute path.
    pub file: String,
    /// Which audits read the file.
    pub scope: ConfigScope,
}

/// Which audits read a [`ConfigFile`]. A closed set.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum ConfigScope {
    /// The root of the repository this audit found, or the `--repo`
    /// directory: the setting travels with the tool, and anc reads it on
    /// every audit of that repository.
    Repository,
    /// The root of the tool's own repository, which this audit could not
    /// find because the target sits outside any repository: anc reads it
    /// from a checkout, or through `--repo <checkout>`.
    ToolRepository,
    /// The user-level file: personal vocabulary that applies to every tool
    /// audited on this machine.
    User,
}

/// The `.anc.toml` setting a verdict depended on. The scorecard renders every
/// variant as the Pass row's `evidence`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum Mitigation {
    /// `p6-standard-names` recognized subcommands through `[p6]
    /// domain_verbs`; the structured counts also surface as row fields.
    DomainVerbs(MitigationInfo),
    /// Any other setting: the prose names the setting, the values it
    /// contributed, and the file that supplied them.
    Config(String),
    /// `p5-force-yes` read `[p5] not_destructive`. Set on a row of any status,
    /// because a waiver shapes a Skip or a Fail as much as a Pass. `evidence`
    /// is the Pass row's prose; any other status carries it in its own
    /// evidence.
    NotDestructive {
        waivers: Vec<Waiver>,
        evidence: String,
    },
}

/// A subcommand `[p5] not_destructive` took out of `p5-force-yes`'s
/// destructive set, on the author's claim that it does not have the effect
/// P5 defines.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Waiver {
    /// The subcommand, spelled as the help lists it.
    pub subcommand: String,
    /// The file that declared it, named the way evidence names files: never
    /// an absolute path.
    pub file: String,
}

/// Transparency metadata attached to an `AuditResult` when
/// `p6-standard-names` passed because one or more subcommands matched the
/// audit target's `.anc.toml [p6] domain_verbs` list (not the built-in
/// `STANDARD_VERBS`). Distinct from `evidence`, which is prose;
/// `MitigationInfo` is the structured signal a downstream consumer
/// (scorecard renderer, leaderboard) can dispatch on without parsing the
/// evidence string.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MitigationInfo {
    /// True iff the verdict was assisted by the named opt-in. Always present
    /// when `MitigationInfo` itself is present (the `Some` sentinel of the
    /// parent `Option` is the same fact, but consumers find the explicit
    /// flag easier to dispatch on).
    pub using_domain_verbs: bool,
    /// Count of subcommands recognized via `domain_verbs` (not via the
    /// built-in standard-verb list).
    pub domain_match_count: usize,
    /// Up to the first 5 domain-verb matches in encounter order, for
    /// display alongside the evidence string. Truncated set; consumers that
    /// need every match should re-derive from the CLI's `--help` output.
    pub domain_match_examples: Vec<String>,
    /// Count of subcommands recognized via the built-in `STANDARD_VERBS`
    /// list (not via `domain_verbs`). Combined with `domain_match_count`,
    /// this lets a consumer compute the recognized fraction without
    /// re-running the audit probe.
    pub builtin_match_count: usize,
    /// Total subcommand count (denominator of the "recognized" fraction).
    pub subcommand_total: usize,
}

/// A source location where a violation was found.
#[derive(Debug, Clone, Serialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub text: String,
}
