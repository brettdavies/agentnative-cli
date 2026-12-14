# agentnative

The agent-native CLI linter. Audits whether CLI tools follow 7 agent-readiness principles.

## Architecture

Two-layer audit system:

- **Behavioral audits**: run the compiled binary, language-agnostic (any CLI)
- **Source audits**: ast-grep pattern matching via bundled `ast-grep-core` crate (Rust, Python at launch)
- **Project audits**: file existence, manifest inspection

A directory target is a package inventory, not one manifest. `src/project/` reads the root's workspace declarations
(Cargo, npm or yarn, `pnpm`, `go.work`, `uv`), scans for manifests with the `ignore` walker (repo `.gitignore` and
`.git/info/exclude`, never global excludes; hidden, `target`, `node_modules`, `vendor`, `venv`, `dist`, `build`, and
`tests` skipped), and finds candidates only among the bins packages declare and have built. `select.rs` grades one
candidate, or stops with `binary-ambiguous` and one `--bin` command each. `Project::grade` sets `language`,
`manifest_path`, and `binary_paths` from the graded package, so manifest-reading audits and the tool identity follow it;
with nothing graded, `Project::anchor_ungraded` picks the one bin-declaring package, and with several,
`Project::manifest_skip` gives those audits their Skip evidence. Source audits run once per language present
(`Project::languages`), reading `Project::parsed_files(language)` in path order from `scan::source_walker`, which also
skips an `examples` directory beside a manifest or at the root; `audits::source::pass` parses each file once for every
source audit of its language, and `audits::source::merge_shared` folds an audit id both languages report into one row.
The README's "What a directory audit grades" section is the user-facing contract.

Design doc: `~/.gstack/projects/brettdavies-agentnative/brett-main-design-20260327-214808.md`

## Skill Routing

When the user's request matches an available skill, ALWAYS invoke it using the Skill tool as your FIRST action. Do NOT
answer directly, do NOT use other tools first.

**gstack skills (ideation, planning, shipping, ops):**

- Product ideas, "is this worth building", brainstorming → invoke office-hours
- Plan review, scope challenge, "think bigger" → invoke autoplan (or plan-ceo-review, plan-eng-review)
- Ship, deploy, push, create PR → invoke ship
- Bugs, errors, "why is this broken" → invoke investigate
- What did we learn, persist learnings → invoke learn
- Weekly retro → invoke retro
- Security audit → invoke cso
- Second opinion → invoke codex

**compound-engineering skills (code loop):**

- Implementation plan from repo code → invoke ce-plan
- Write code following a plan → invoke ce-work
- Code review before PR → invoke ce-review
- Document solution in docs/solutions/ → invoke ce-compound

For the full routing table, see `~/.claude/skills/docs/workflow-routing.md`.

## Documented Solutions

`docs/solutions/` (symlink to `~/dev/solutions-docs/`) is a searchable archive of past solutions and best practices,
organized by category with YAML frontmatter (`module`, `tags`, `problem_type`). Search with
`qmd query "<topic>" --collection solutions`. Relevant when implementing or debugging in documented areas.

`CONCEPTS.md` at the repo root holds the project's shared domain vocabulary (Requirement, Scorecard, Audit and its
layers, Audit profile), relevant when orienting to the codebase or discussing domain concepts.

## gstack Project History

This project was designed in the `brettdavies/agent-skills` repo, then moved here. gstack project data (design doc, eng
review, naming rationale, review history) has been copied to `~/.gstack/projects/brettdavies-agentnative/`.

Key decisions already made:

- Name: `agentnative` with `anc` alias (see naming rationale)
- Approach B: bundled ast-grep hybrid (behavioral + source audits)
- ast-grep-core v0.42.0 validated via spike (3 PoC audits, 18 tests pass)
- Eng review: CLEARED, 10 issues resolved, 1 critical gap addressed
- Codex review: 12 findings, 3 actioned

## Conventions

- `ast-grep-core` and `ast-grep-language` pinned to exact version (`=0.42.3`) because the API is pre-1.0
- `Position` uses `.line()` / `.column(&node)` methods, not tuple access
- Pre-build `Pattern` objects for `find_all()`; `&str` rebuilds on every node
- Feature flag is `tree-sitter-rust`, not `language-rust`
- Edition 2024, dual MIT/Apache-2.0 license

## Source Audit Convention

Source audits that parse share one parse per file per run, through `src/audits/source/pass.rs`:

- **Struct** implements `Audit` (`id()`, `label()`, `group()`, `layer()`, `applicable()`, `run()`) and `SourceScan<L>`
  for its language (`ast_grep_language::Rust` or `Python`), and returns `Some(Scanner::Rust(self))` or
  `Some(Scanner::Python(self))` from `Audit::scanner()`.
- **`scan()`** takes a `&SourceFile<'_, L>`, parsed once (`label()` for evidence, `source()`, `root()`,
  `include_tests()`), and returns the audit's typed per-file finding. Most audits keep an `audit_x(file)` helper that
  returns `AuditStatus` as the unit-testable core. Patterns are `LazyLock<Pattern>` statics, compiled once, and several
  patterns share one walk through `source::has_any`, `source::any_match`, or `source::locations_each`, which keeps
  per-pattern evidence order. No audit parses a whole file itself; `macro_interior.rs` re-parses macro interiors, not
  files.
- **`run()`** takes the findings in path order with `pass::findings(project, language, lang, self)` and aggregates them.
  Before the audit loop, `main::run` calls `pass::prepare` for each language's applicable, unsuppressed source audits,
  so each file is parsed once for all of them and its tree dropped before the next. With nothing prepared (unit tests,
  direct callers), `pass::findings` scans that audit alone through the same code. Findings are keyed by language and
  audit id, because `p6-no-color`, `p4-enumerate-valid-set`, and `p6-sigterm` share an id across Rust and Python; a
  debug assertion fails when an audit runs after its language was prepared without it.
- **Text-only audits** (`p6-timeout`, `p1-tty-detection-source`, `p2-output-module`, `p6-sigterm`) never parse; they
  iterate `project.parsed_files(language)`, which is in path order too.
- **No `Audit` impl constructs `AuditResult` outside its own `run()`.** `run()` is the sole place each audit assembles
  its own result; never hardcode ID/group/layer/label string literals in `audit_x()` or anywhere outside `run()`. The
  runtime layer (`main::run`'s error and `--audit-profile` suppression branches) legitimately constructs `AuditResult`
  as a *second* site, since it's the runner, not an `Audit` impl, and it uses `audit.id()`, `audit.label()`,
  `audit.group()`, `audit.layer()` from the trait (never string literals). Test doubles (`FakeAudit` in
  `src/principles/matrix.rs` and `src/scorecard/mod.rs`) similarly sidestep the rule by design.
- **`label()` returns `&'static str`** and feeds the `label` field in `run()`'s `AuditResult`. Having the label on the
  trait also means the suppression and error branches can show the human label instead of falling back to the opaque
  `id`. See `src/audit.rs`.
- **Tests call `audit_x()`** (or `scan()`) on `pass::rust(source, file)` or `pass::python(source, file)` and match on
  the finding directly, not `result.status`.

This prevents ID triplication (the same string literal in `id()`, `run()`, and `audit_x()`) and ensures the `Audit`
trait is the single source of truth for audit metadata.

Shared tree helpers live in `src/source.rs`; do not write private per-language parse helpers in individual audit files.

## Principle Registry

`src/principles/registry.rs` is the single source of truth linking spec requirements (MUSTs, SHOULDs, MAYs across P1–P8)
to the audits that verify them. IDs follow `p{N}-{level}-{key}` and are stable once published; scorecards and the
coverage matrix pin against them.

- Add requirements by appending to the `REQUIREMENTS` static slice, grouped by principle then level (MUST → SHOULD →
  MAY).
- Bumping `registry_size_matches_spec` or `level_counts_match_spec` is a deliberate act; the tests exist to flag
  unintentional growth. Update both counter tests plus the summary prose in `docs/coverage-matrix.md` when the registry
  grows.
- `Applicability::Universal` means every CLI; `Applicability::Conditional(reason)` names the gate in prose so the matrix
  and the site `/coverage` page can render it.
- `ExceptionCategory` drives `--audit-profile` suppression. The `SUPPRESSION_TABLE` maps each variant to the audit IDs
  it suppresses; drift tests fail the build if a category has no entry or a listed audit ID isn't in the catalog. Adding
  a fifth category requires a plan revision. The four v0.1.3 categories (`human-tui`, `file-traversal`, `posix-utility`,
  `diagnostic-only`) are the committed surface.

## covers() Declaration

Each `Audit` declares which requirements it evidences via `fn covers(&self) -> &'static [&'static str]`. The default
returns `&[]`; audits opt in explicitly. Return a static slice; never allocate. For an audit that verifies multiple
requirements, list them all:

```rust
fn covers(&self) -> &'static [&'static str] {
    &["p1-must-no-interactive", "p1-should-tty-detection"]
}
```

The drift detector (`dangling_cover_ids` in `src/principles/matrix.rs`) fails the build if any ID returned by `covers()`
is missing from the registry, so typos surface at test time, not at render time.

An audit whose covered rows can disagree gives a differing row its own status in `AuditResult.row_statuses`, keyed by
one of its `covers()` ids; a debug assertion in `fan_out_per_row` (`src/scorecard/mod.rs`) fails on any other key.

## Coverage Matrix Artifact Lifecycle

`anc emit coverage-matrix` emits two committed artifacts:

- `docs/coverage-matrix.md`: human-readable table, grouped by principle.
- `coverage/matrix.json`: machine-readable (`schema_version: "0.1"`, pre-release-shape per the project's `0.x`
  convention; bumps additively until the first public release locks the shape), consumed by the `agentnative-site`
  `/coverage` page.

Both files are tracked in git, not `.gitignore`d. `anc emit coverage-matrix --check` exits non-zero when the committed
artifacts disagree with the current registry + `covers()` declarations. The integration test
`test_emit_coverage_matrix_drift_check_passes_on_committed_artifacts` mirrors this behavior so CI catches drift from
either source.

Regenerate whenever you add a requirement, change an audit's `covers()`, or rename an audit ID. The regeneration is a
deliberate commit, not a build-time artifact; the matrix is citable from outside this repo.

## Scorecard JSON fields

`src/scorecard/mod.rs` emits `schema_version: "0.10"`. The schema evolves additively during the `0.x` pre-launch window;
consumers feature-detect each addition rather than pinning exact shape.

`schema/scorecard.schema.json` is the hand-written JSON Schema for this shape, and `anc emit schema` prints it. The file
is the contract: its descriptions, closed value sets, formats, and `additionalProperties: false` exist nowhere else.
`hand_written_schema_matches_the_serialized_shape` (`src/scorecard/schema_drift.rs`) derives the shape from the
serialized types with `schemars`, a dev-dependency compiled only under `cfg(test)`, and names every path where the file
disagrees on a property name, a `required` list, or a type. A shape change edits the file by hand, with
`SCHEMA_VERSION`, the `$id`, and the root description, which `tests/scorecard_schema_v05.rs` pins to `SCHEMA_VERSION`. A
new serialized struct takes `#[cfg_attr(test, derive(schemars::JsonSchema))]`. The reasoning is in
`docs/plans/spikes/2026-10-27-scorecard-schema-derive-spike.md`.

Cumulative history:

- `0.2`: `coverage_summary` (three-way `{must, should, may} × {total, verified}` counts), `audience`, `audit_profile`.
- `0.3`: `spec_version` (vendored agentnative-spec version, sourced by `build.rs` from `src/principles/spec/VERSION`).
- `0.4`: four top-level objects making the scorecard self-describing: `tool`, `anc`, `run`, `target`.
- `0.5`: `badge` block surfacing agent-native badge eligibility, embed snippet, and badge/scorecard URLs derived from
  the live run.
- `0.6`: 7-status taxonomy (`opt_out` and `n_a` added to `status`), matching counters in `summary`, `tier` on each
  result, one result per requirement row instead of per-`audit_id` (an audit that covers no requirement keeps one row
  under its own id), antecedent propagation for conditional rows.
- `0.7`: reserved bump for the role-based JSON-error-envelope validator reframe (PR #79). Shape unchanged from `0.6`.
- `0.8`: optional `using_domain_verbs: bool` and `domain_match_count: usize` on each result row, populated when
  `p6-standard-names` Passes via per-CLI `.anc.toml [p6] domain_verbs` recognition; Pass evidence string is populated
  with the built-in vs domain ratio. Fields are absent (not `null`) from rows that did not consult `domain_verbs`.
- `0.9`: optional `config_hint` on a result row whose warning a `.anc.toml` setting would clear. The `0.9` schema
  document declares every row field and value the runtime emits, the `0.8` row fields and `low` confidence included.
- `0.10`: optional `waivers` on a result row whose verdict `.anc.toml [p5] not_destructive` shaped.

Existing field semantics:

- `coverage_summary`: populated every run. Audits suppressed by `--audit-profile` do not count toward `verified`.
- `audience`: `Option<String>`, derived by `src/scorecard/audience.rs::classify()` from the 4 signal behavioral audits.
  Emits `"agent-optimized"`, `"mixed"`, `"human-primary"`, or `null` when any signal audit is missing (including
  `--audit-profile` suppression). Read-only over results; never gates totals or exit codes. Per CEO review Finding #3,
  label mismatches are fixed via registry, not classifier logic.
- `audit_profile`: `Option<String>`, echoes the applied `--audit-profile` flag value (`"human-tui"`, `"file-traversal"`,
  `"posix-utility"`, `"diagnostic-only"`). `null` when no profile is set.
- `spec_version`: `&'static str`, the vendored spec version this `anc` build was compiled against.

`0.4` additions (defined as serde-derived sub-structs in `src/scorecard/mod.rs`):

- `tool`: `ToolInfo { name: String, binary: Option<String>, version: Option<String> }`. Built in `main.rs`'s
  `build_tool_info`. Project mode prefers the manifest version (`Cargo.toml`/`pyproject.toml`); command/binary mode
  probes `<bin> --version`, then each short alias its help declares as a version flag, via a fresh `BinaryRunner` with a
  2-second timeout. Self-spawn guard compares the resolved binary path against `std::env::current_exe()`; recursion
  declined → `tool.version: null`.
- `anc`: `AncInfo { version: &'static str }`. `version` is a build-time constant emitted by `build.rs` into
  `$OUT_DIR/build_info.rs` (re-exported from `src/build_info.rs`). The `commit` field shipped pre-`0.5` was dropped
  before the v0.3.0 tag: the version pin is sufficient build identity for scorecard consumers and the
  `cargo:rerun-if-changed` watches on `.git/` made cached-build SHAs fragile across local commits.
- `run`: `RunInfo { invocation, started_at, duration_ms, platform: { os, arch } }`. `invocation` is captured **before**
  `inject_default_subcommand` rewrites argv (so `anc .` records as `"anc ."`, not `"anc audit ."`). `started_at` is RFC
  3339 UTC via the `time` crate (pinned `=0.3.45`). `duration_ms` uses `Instant` for monotonic measurement.
  `platform.{os,arch}` come from `std::env::consts`.
- `target`: `TargetInfo { kind: String, path: Option<String>, command: Option<String> }`. `kind` is one of `"project"`,
  `"binary"`, `"command"`. `path` is the **basename** of the resolved target (directory name in project mode, file name
  in binary mode), never the absolute path, which would leak operator PII (home-dir username, org/employer dir
  structure) into committed scorecards, README badge URLs, and any agent-posted artifact. `null` for `command` mode.
  Pathological paths where `Path::file_name()` returns `None` (e.g. `/`, `..`) fall back to `null`. The unused field is
  always `null`, never missing. See `src/main.rs::build_target_info` for the leak-vector rationale; the regression guard
  lives in `tests/scorecard_schema_v05.rs::schema_v05_target_path_carries_no_separators`.

`0.5` addition (`BadgeInfo` in `src/scorecard/mod.rs`):

- `badge`: `BadgeInfo { eligible, score_pct, embed_markdown, scorecard_url, badge_url, convention_url }`. Computed by
  `compute_badge(results, tool_name)` via `score_pct`, the credit-weighted, behavioral-only leaderboard formula from
  `agentnative-spec` `principles/scoring.md`: over the denominator set `D` (behavioral rows whose status is in
  `{pass, warn, fail, opt_out}`), `score_pct = round(100 × Σ w(tier)·credit / Σ w(tier))` with `credit(pass)=1.0`,
  `credit(warn)=0.5`, `credit(fail)=credit(opt_out)=0.0`, and tier weights flat (`W_MUST = W_SHOULD = W_MAY = 1.0`, a
  tunable parameter). `n_a` / `skip` / `error` and every non-behavioral (source/project) row are excluded from `D`;
  source-only runs therefore have an empty `D` and score `0`. `eligible` is true iff
  `score_pct >= BADGE_ELIGIBILITY_FLOOR_PCT` (currently `70`) **and** a tool slug was derivable; `embed_markdown` is
  `Some` only when `eligible` (the do-not-nag contract from the site's badge convention). `scorecard_url` / `badge_url`
  are populated whenever a slug exists, even below the floor, because the site renders an SVG for every scored tool so a
  regression below the floor shifts color rather than 404s. `convention_url` is the fixed `https://anc.dev/badge`
  pointer. URLs are anchored at `BADGE_BASE_URL = "https://anc.dev"` so the URL pattern lives in one place. Authority
  for the formula, floor, and cohort bands is `principles/scoring.md`; the site renders the band colors. Text mode
  (`--output text`) appends a post-summary hint via `BadgeInfo::text_hint()` when `eligible`; the same `tool.name` is
  used for the slug so the JSON `embed_markdown` and the printed hint can never disagree.

`0.8` addition (`Mitigation` carrier on `AuditResult`):

- `AuditResult.mitigation: Option<Mitigation>` is set when a verdict depended on a `.anc.toml` setting. The semantic
  contract is "this verdict depended on a self-declared opt-in; here is what assisted." `Mitigation` has three variants:
  - `DomainVerbs(MitigationInfo)`: `MitigationInfo { using_domain_verbs, domain_match_count, domain_match_examples,
    builtin_match_count, subcommand_total }`, filled by `src/audits/behavioral/standard_names.rs` when
    `p6-standard-names` Passes because one or more subcommands were recognized via `.anc.toml [p6] domain_verbs` (rather
    than the built-in `STANDARD_VERBS` list), with the bifurcated match counts and the first
    `DOMAIN_MATCH_EXAMPLES_LIMIT` (5) matched domain-verb names in encounter order.
  - `Config(String)`: every other setting. The prose names the setting, what it contributed, and the file that supplied
    it, cited through `anc_toml::Sourced::cite` (`destroy accepts --noconfirm via .anc.toml [p5].confirm_flags`). An
    audit that credits a setting returns a `types::Verdict { status, mitigation }` from its core helper.
  - `NotDestructive { waivers, evidence }`: `p5-force-yes` read `[p5] not_destructive`, on a row of any status. See the
    `0.10` addition below.
- `AuditResultView` surfaces two top-level fields from the `DomainVerbs` variant: `using_domain_verbs: Option<bool>` and
  `domain_match_count: Option<usize>`. Both use `skip_serializing_if = "Option::is_none"` so they are absent from every
  other row. `scorecard::pass_row_evidence` composes a Pass row's `evidence`: `AuditResult.pass_evidence` (what the
  audit observed, such as the subcommands and flags `p7-limit` matched) first, then the mitigation prose
  (`format_pass_evidence` for `DomainVerbs`, the prose itself for the others), joined by a semicolon. A Pass with
  neither keeps `evidence: null`. A setting that shapes a non-Pass verdict says so in that status's own evidence string.

`0.9` addition (`ConfigHint` carrier on `AuditResult`):

- `ConfigHint { files, domain_verbs, docs }` is attached to an `AuditResult` when a warning is one a `.anc.toml` setting
  would clear and no config supplied it. Today's only producer is `standard_names.rs`: a `p6-standard-names` Warn with
  no `domain_verbs` applied carries the flagged verbs (lowercase, `--help` order), the files the setting can go in, and
  `anc_toml::DOCS_URL`. A Warn that config shaped, a Pass, and the Warn an unreadable chain produces carry none.
- `files` lists `ConfigFile { file, scope }`, the repository's `.anc.toml` first, then the user-level file when one is
  configured. `scope` is `repository` (the git root or `--repo`), `tool-repository` (a target outside any repository:
  the tool's own checkout, read through `--repo`), or `user` (every audit on the machine). `file` follows the evidence
  display rule: `.anc.toml`, `~/.anc.toml`, or `$AGENTNATIVE_HOME_CONFIG`, never an absolute path.
  `Project.anc_config.settings_files` holds them, resolved once per run with the chain. Where anc looks is documented
  once, in the README's [Configuration](README.md#configuration-anctoml) section.
- `AuditResultView.config_hint` mirrors the carrier with `skip_serializing_if = "Option::is_none"`, the
  `audience_reason` pattern: absent from every row without a hint. Text mode prints it under the row, with the evidence
  lines: one `hint:` line, then one line per file saying which audits read it.

`0.10` addition (`Mitigation::NotDestructive` carrier on `AuditResult`):

- `Waiver { subcommand, file }` names one subcommand a `[p5] not_destructive` entry took out of `p5-force-yes`'s
  destructive set and the file that declared it. P5 defines destructive by effect, the audit can only read names, so the
  entry is the author's claim and the row records it.
- `read_not_destructive` (`src/audits/behavioral/force_yes.rs`) applies an entry that is lowercase and names a
  subcommand the top-level help lists. Any other entry is not applied, and the row's evidence says why; it never changes
  a status on its own. An entry for a listed subcommand whose name does not read as destructive has nothing to waive.
- `ALWAYS_DESTRUCTIVE` (`src/audits/behavioral/destructive_ops.rs`) holds `delete`, `destroy`, `purge`, and `wipe`, which
  P5 says a declaration cannot cover. An entry for one is refused, in any case and whether or not the help lists it, so
  the subcommand stays in the destructive set and the row's evidence names the entry. It compares the whole name, so
  `delete-key` stays open to a declaration.
- `AuditResultView.waivers` mirrors the carrier with `skip_serializing_if = "Vec::is_empty"`: absent from every row
  without a waiver, on any status. The carrier sits on `Mitigation` rather than as a new `AuditResult` field because
  every `Audit::run()` builds that struct literally. `evidence` on the variant is the Pass row's prose, and text mode
  prints it under a passing row, which no other mitigation does: a declaration that did nothing must not be silent.

Always-present null contract: `tool.version`, `tool.binary`, `target.path`, `target.command` serialize as JSON `null`
when not applicable, never as missing keys. Consumers can access these paths unconditionally. The exception is
`audience_reason`, which uses `skip_serializing_if = "Option::is_none"`; its absence carries information (audience has a
label). The `0.8` `using_domain_verbs` / `domain_match_count` fields follow the `audience_reason` pattern (absent when
not applicable) — *not* the `tool.version` always-present-null pattern — because their absence is itself the signal that
no mitigation was needed.

Consumers (notably the site's `/score/<tool>` page) must feature-detect the new fields, since pre-`0.4` scorecards lack
the four metadata blocks; pre-`0.5` scorecards lack `badge`. The site's `agentnative-site/registry.yaml` will eventually
drop its parallel `version` / `scored_at` fields once consumers read those facts from the scorecard's `tool.version` /
`run.started_at`. That follow-up lives in the `agentnative-site` repo, not here.

## Skill Install Verb

`anc skill install <host>` and `anc skill update <host>` put the hosted skill package into a host's canonical skills
directory. The package is the gzip-compressed ustar archive that the record at `https://anc.dev/skill.json` names.

Two sources feed the verb, and neither can stand in for the other:

- **Destinations are compile-time data.** The host map is **build-time-generated** from `src/skill_install/skill.json`
  (a copy of the `destinations` and descriptive keys of `agentnative-site/src/data/skill/skill.json`) into
  `$OUT_DIR/generated_hosts.rs` by `build.rs::emit_skill_hosts`, which delegates to `build_support/skill_hosts.rs`.
  `src/skill_install.rs` `include!`s the generated file; there is no hand-maintained host enum or destination table. To
  add or change a host, edit `skill.json` (or run `bash scripts/sync-skill-fixture.sh` to pull the upstream site
  contract) and `cargo build` regenerates the Rust map. The checks mirror the site's `loadSkillData`: the required keys
  are present, `version`, `source`, `install`, `update`, and `anc_min_version` are absent, and every destination starts
  with `~/`, holds no empty, `.`, or `..` segment, and ends with `/agent-native-cli`. A failure names the key.
- **The package is read at run time.** `src/skill_install/record.rs` reads `name`, `version`, and
  `source.{type,url,digest,size}` from the live record, and nothing else. The record cannot name a destination, so a
  record that changes cannot move where files land.

CI catches drift between the committed fixture and the upstream site contract:

- `scripts/sync-skill-fixture.sh --check` (CI workflow `skill-fixture-drift.yml`) clones the upstream site at
  `SKILL_SITE_REF` (default `dev`, since the site uses a dev/main forever-branch flow) and `cmp`s the live blob against
  `src/skill_install/skill.json`. Runs on every pull request.

Drift between the fixture and the generated Rust map cannot occur within a single build: `cargo:rerun-if-changed` on the
JSON file and on `build_support/skill_hosts.rs` forces regeneration whenever either moves.

The module splits by responsibility: `record.rs` parses the record, `fetch.rs` runs `curl`, `archive.rs` reads the
archive, `stage.rs` writes and swaps directories, and `skill_install.rs` holds the envelope and the verbs.

**The download.** `fetch.rs` spawns `curl` through `Command::args`, never a shell, with stdin closed. The vector is
pinned by `the_https_record_vector_is_pinned` and `the_loopback_archive_vector_is_pinned`: `-q` first so no `.curlrc` is
read; `--proto` and `--proto-redir` set to `=https` (or `=http` for a loopback URL); `--location --max-redirs 0`, so a
redirect exits 47 where `--fail` alone would exit 0 on a 3xx; `--fail`; `--globoff`, so a URL is one request;
`--silent --show-error`; `--max-filesize` (the record's 1 MiB cap, or the record's `size` for the archive); and
`--max-time 60`. The user's proxy variables stay in the environment. A missing `curl` is `curl-not-found`. `SHA-256` is
`sha2`, gunzip is `flate2`'s Rust backend, and the tar reader is in-process, so the skill verbs add no TLS stack and
no C dependency of their own.

**The record rules** (`record.rs`): `name` is `agent-native-cli`; `version` uses `[A-Za-z0-9.+-]`; `source.type` is
`archive`; `source.digest` is `sha256:` and 64 lowercase hex digits; `source.size` is 1 to 16 MiB; and `source.url` is
`https://`, or `http://` to `127.0.0.1` or `localhost`, carries no user info, whitespace, control characters, or
`[ ] { }`, and shares the record's scheme, host, and port. The record is at most 1 MiB. A record that breaks one rule is
`record-invalid`.

**The archive rules** (`archive.rs`), all checked before a byte reaches disk. The download's length and SHA-256 match
the record. Every entry is a regular file, with no link, directory, or extended header. Each path is relative and
`/`-separated, and each segment matches `[A-Za-z0-9._-]+`, is neither `.` nor `..`, does not end in `.`, and is not a
Windows device name (`NUL`, `CON.txt`, `COM1`). No path repeats, and no path is a directory of another. `SKILL.md` sits
at the root and its frontmatter names `agent-native-cli`. The archive holds at most 512 files and 16 MiB unpacked, and
the decompressed stream is bounded too. A length or digest difference is `digest-mismatch`; any other broken rule is
`package-invalid`.

**The write** (`stage.rs`). The package is written to a hidden sibling of the destination (`.<name>.anc-install-<pid>`;
an update's old install waits at `.<name>.anc-update-<pid>`), with every file created exclusively, so a stale directory
is replaced and a file in the way is an error. An install renames the staging directory into place. An update moves the
old install aside only once staging is complete, renames the staging directory in, and deletes the old install last.
When the swap fails, the old install is moved back, and the error names where it is if even that fails. A download file
and a staging directory are removed on every path out.

**`ANC_SKILL_RECORD_URL`** is a test seam read only under `cfg(debug_assertions)`. It replaces the record URL and passes
the same URL rules as the record's archive URL: `https://`, or loopback `http://`. A release build never reads it, and
`tests/skill_install.rs::hosted` runs against a loopback server in the debug profile only.

**Envelope.** `skill-install` and `skill-update` envelopes carry `url`, `digest`, and `version` once the record was read
and accepted. `exit_code` is `curl`'s exit status on `record-unreadable` and `download-failed`, and `1`, the status
`anc` exits with, on `write-failed`. The reasons are `destination-not-empty`, `destination-is-file`, `home-not-set`,
`curl-not-found`, `record-unreadable`, `record-invalid`, `download-failed`, `digest-mismatch`, `package-invalid`, and
`write-failed`: a write beside the destination that failed (`stage::WriteError`), whether creating the directory the
destination goes in, creating the download file, writing the staging directory, or the swap. Its envelope names the
`path` the write was creating or moving, or on a dry run the directory the write would be in. `place` creates the
directory the destination goes in for each host before it reads the package `--all` shares, and a download file that
could not be created, or that `curl` could not write (exit 23), is not kept, so each host reports its own write. Every
error envelope carries a `message` and a `next_step` (`json_error::NextStep`)
whose `command` is `anc skill <verb> <host>` for the host that failed, with `--dry-run` on a dry run and without
`--output` or `--all`. Its `action` is `retry` on `record-unreadable` and `download-failed` when `curl`'s exit is one a
later run can clear (`CURL_TRANSIENT`), `report-issue` on `record-invalid`, `digest-mismatch`, `package-invalid`, and a
refused redirect (exit 47), and `fix-environment` on every other reason and `curl` exit. A success carries neither. An
I/O failure that is not such a write, such as reading the destination or the download, is an `AppError`: exit 2, with an
`app-error` envelope on stderr under `--output json` whose `next_step` is `fix-environment` with that same `command`,
for one host and under `--all` alike. `report_host_error` adds `host`, and `path` when `AppError::path` names one: the
absolute path the destination check was reading, which is the link's target once `check_destination` has resolved a
link. In text mode its `error:` line names the host when the run covers several hosts. `DestReadFailed`'s message ends
with what to do. The dry-run `command`
is `anc skill <verb> <host>`, and `would_succeed` covers
the record, what the destination holds, and whether the directories the install writes in can be written:
`stage::check_writes` asks `faccessat(AT_EACCESS)` on unix and checks only that each is a directory on Windows, and
writes nothing. A directory it cannot write in is `write-failed`, with the live run's message. Free space and quota are
not covered. `--all` makes one record request and one archive request for every host, and
another archive request only after a host whose directory could not take the download.

**Rules for changes touching skill install:**

- NEVER call `Command::env_clear()`; it strips PATH and breaks `curl`'s helper resolution. Use `env_remove` per var.
- NEVER use `sh -c` or any shell-mediated invocation. Tokens go directly to `curl` via `Command::args`.
- NEVER let the record name a destination. Destinations come from the compiled host map only.
- NEVER read `ANC_SKILL_RECORD_URL` outside `cfg(debug_assertions)`.
- NEVER write to the destination before the archive passed every rule above. Stage, then rename.
- NEVER hand-edit `SkillHost`, `KNOWN_HOSTS`, `resolve_host`, or `host_envelope_str` in `src/skill_install.rs`. Those
  identifiers come from the generated `$OUT_DIR/generated_hosts.rs` and any apparent definition in source is the
  `include!` macro. To add a host, edit `src/skill_install/skill.json` (or run the sync script) and rebuild.
- The codegen rejects a malformed `destinations` map at build time, mirroring `agentnative-site/src/build/skill.mjs`, so
  the two binaries reject the same inputs.

## Dogfooding Safety

Behavioral audits spawn the target binary as a child process. When dogfooding (`anc audit .`), the target IS
agentnative. Three rules guard the probe:

1. **Bare invocation prints help** (`cli.rs`): `arg_required_else_help = true` means children spawned with no args get
   instant help output instead of running `audit .`. This is also correct CLI behavior (P1 principle).
2. **Safe probing only** (`json_output.rs`): Subcommands are probed with `--help`/`--version` suffixes only, never bare.
   Bare `subcmd --output json` is unsafe for any CLI with side-effecting subcommands. A command path two levels deep is
   probed with `--help` alone (`validate_json_output`, `SAFE_SUFFIXES[..1]`), because `--version` is safe only where the
   command defines it, and a parser that skips options it does not know would run the command. The one call outside
   those suffixes is a `.anc.toml [p2] json_probe`: `run_declared_probe` runs the declared arguments exactly as written,
   through the same `BinaryRunner` (no shell, timeout, closed stdin), because the tool's repository or the operator
   chose them. An empty declaration declares nothing, so the bare invocation never runs. The JSON error audits' bad-flag
   probe of a subcommand ends in `--help` (`error_probe.rs`): a parser that rejects unknown flags stops at the bad flag,
   and any other prints help instead of running the subcommand, which leaves the row `skip`.
3. **Binary discovery picks the newer of release/debug by mtime** (`src/project/bins.rs::rust_artifact`): when both
   `release/<bin>` and `debug/<bin>` exist in a target directory, the function returns the one with the more recent
   mtime. The target directory is cargo's (`src/project/cargo_target.rs`): `CARGO_TARGET_DIR`, else what
   `cargo metadata` reports at the audit root, else `<root>/target`. Avoids the stale-release-binary trap in dev
   workflows where `cargo run`/`cargo test` only refresh debug. CI scenarios where only one profile is built fall
   through cleanly to the existence check. Ties go to debug (cargo's dev-flow default). Test coverage:
   `test_discover_picks_newer_artifact_by_mtime` + `test_discover_picks_release_when_newer`. Backstory:
   `docs/solutions/test-failures/stale-release-binary-dogfood-fail-2026-05-07.md`.

**Rules for new behavioral audits:**

- NEVER probe subcommands without `--help`/`--version` suffixes, except through a declared `[p2] json_probe`
- NEVER remove `arg_required_else_help` from `Cli`; it prevents recursive self-invocation
- NEVER revert binary discovery to the always-prefer-release shape (rule 3); that pattern silently masked
  `p2-must-schema-print` regressions during the v0.4.0 spec sync

**Tests that audit this repository** go through `self_audit` in `tests/common/self_audit.rs`. A probe never audits: one
`anc audit .` runs its probes one at a time, each `--help`, `-h`, `--version`, `-V`, the bad flag, or bare. The cost is
the source layer, about 7 CPU-seconds per audit in a debug build, and libtest runs one test per core. `self_audit` runs
each distinct invocation once per test binary under `cargo test`, sharing the result in memory, and once per run under
cargo-nextest, which CI uses and which starts a process per test: the first process to ask writes the result to
`anc-test-self-audits/<NEXTEST_RUN_ID>/` in the system temp directory, in a file named by a hash of the arguments and
the `anc` binary's path, size, and modification time, so no other build and no later run reads it, and the run's other
processes wait on a lock beside it and read it. Each audit runs with `AGENTNATIVE_JOBS=1` so the source layer reads on
one thread, and holds one of `SLOTS` (4) lock files in the system temp directory while it runs, so audits of this
repository run four at a time across every test run on the machine. `tests/self_audit_guard.rs` fails on a spawn that
passes `"."` from the package root without it.

## CI and Quality

**Toolchain pin:** `rust-toolchain.toml` pins the channel to a specific `X.Y.Z` version with a trailing comment naming
the rustc commit SHA. Rustup reads this file on every `cargo` invocation, so both local and CI snap to identical bits.
Rustup verifies component SHA256s from the distribution manifest, so the version pin is effectively a SHA pin (the
manifest is the toolchain's "lockfile"). Bumping the toolchain is a reviewed PR that updates `rust-toolchain.toml`; no
runtime `rustup update` anywhere. Policy: bump only after a new stable has aged ≥7 days (supply-chain quarantine).

**Hooks:** both hooks source `scripts/hooks/_lib.sh` (github-repo-setup's hook library) and report every failing step,
not just the first. `scripts/hooks/pre-push` mirrors CI: fmt, clippy with `-Dwarnings`, test and docs for the default
build and `--no-default-features`, MSRV, cargo-deny, shellcheck, shfmt, actionlint, workflow concurrency namespacing,
the libc `#[cfg(unix)]` scan, and the Windows cross-clippy (both builds). It skips the cargo steps when the pushed range
changes no cargo input, by `scripts/cargo-inputs.sh`, the classifier CI's `scope` job runs. `scripts/hooks/pre-commit`
checks only the staged files: `cargo fmt` when a `.rs` file is staged, shellcheck, shfmt, actionlint, and markdownlint
over the staged blobs, so the canonical config's `fix: true` never rewrites a file mid-commit. Tracked in git and
activated via `core.hooksPath`. After cloning, run: `git config core.hooksPath scripts/hooks`

**Windows compatibility:** Only `libc` belongs in `[target.'cfg(unix)'.dependencies]`. All SIGPIPE/signal code must be
inside `#[cfg(unix)]` blocks. The pre-push hook checks this statically.

**After pushing:** Check CI status in the background with `gh run watch --exit-status` (use `run_in_background: true` so
it doesn't block). Report failures when notified.
