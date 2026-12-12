---
title: Flag Capability Detection - Plan
type: feat
status: active
date: 2026-12-10
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Flag Capability Detection - Plan

**Target repos:** `brettdavies/agentnative-cli` (anc, this repo) and `brettdavies/agentnative` (the spec). Unprefixed
paths are in this repo; `spec:` paths are in the spec repo; `site:` paths are in `brettdavies/agentnative-site`.

## Goal Capsule

- **Objective:** a tool that offers a capability an agent needs, such as JSON output, gets credit for it on its
  scorecard whenever its `--help` says so, at any command depth anc may safely read and under any option name. A tool
  that also uses the conventional spelling gets credit for that separately, and two runs of the same tool still produce
  the same scorecard.
- **Means:** P2's capability MUST reads option definitions over a bounded two-level help tree, quiet's and no-pager's
  read the top level (D3), and a conditional SHOULD row grades each conventional spelling (KTD1 to KTD6).
- **Authority:** Brett's direction of 2026-12-10 (Key Decisions K1 to K3) outranks this plan, and D1 to D4 (Open
  Questions) settle what it left open. The spec repo's `CONTRIBUTING.md` and `RELEASES.md` govern spec PRs. This repo's
  `CLAUDE.md` § Dogfooding Safety and § Principle Registry govern anc work. This plan governs scope and sequencing.
- **Execution profile:** PR pairs, each a spec PR to spec `dev` followed by an anc PR to anc `dev`, cut as `feat/`
  branches in standalone clones. Group A (P2) ships first. Groups B (P7 quiet) and C (P6 no-pager) wait on A's anc PR,
  and group D (the U20 guard) waits on A.
- **Stop conditions:**
  - gh 2.106.1 audited with group A's build scores anything other than 72, or `p2-must-output-flag` is anything other
    than `skip`: stop and report the scorecard before opening the anc PR.
  - Any merge, tag, release, or site rescore: stop. Those are the maintainer's and the site session's acts.
- **Who finishes:** Brett merges each PR pair and cuts the spec and anc releases. agentnative-site-prime re-vendors the
  spec, refreshes the coverage matrix, and rescores the registry with the released anc (U10).

---

## Product Contract

### Summary

anc's MUST rows for output format, quiet, and no-pager credit a tool only when its help declares a flag from a fixed
list of names, and P2 reads one subcommand level at most. Under this plan, each of those MUSTs credits an option whose
own help definition says it provides the capability, under any name. P2 also reads one level deeper, inside a fixed
probe budget. The fixed list moves to a new conditional SHOULD row that credits the conventional spelling. No model
reads help text, and every rule is a whole-word text match that a fixture pins.

### Problem Frame

gh 2.106.1 scores 69 with dev anc (`b0d8b80`), one point under the 70 badge floor. Its `p2-must-output-flag` row is
`opt_out`, which counts as zero in the score:

- **Depth.** gh declares its JSON flags on leaf commands (`gh pr list --help`:
  `--json fields  Output JSON with the specified fields`). `p2-json-output` reads the top-level help and the 35
  subcommands directly under it (`src/audits/behavioral/json_output.rs`, `probe_subcommands`).
- **Spelling.** gh's `--json` takes a field list, and `output_flags::JSON_ALIASES` accepts `--json` only without a value
  (`src/audits/behavioral/output_flags.rs`).

gh is one case of a general gap: outside `.anc.toml` declarations, no audit credits an option under an unlisted name on
what its description says. The phrase lists in `flag_meaning.rs` (`Meaning.words`) only rescue a listed single letter. A
tool that ships the capability under another name, or on a deeper command, loses the MUST and its agents lose nothing,
because they read `--help` before they call it.

### Requirements

**Capability rows**

- R1. A split MUST row credits an option whose help definition says it provides the capability, under any name, by the
  rule in KTD3; its canonical names keep counting as they do today.
- R2. A split MUST row never moves down: every definition today's row credits, the capability row credits too.
- R3. `p2-must-output-flag` reads option definitions up to two subcommand levels below the top-level command, inside the
  bound KTD2 sets.

**Spelling rows**

- R4. Each split MUST gets one conditional SHOULD row that passes when a definition providing the capability uses one of
  today's accepted names, warns when every such definition uses another name, and is `n_a` when none provides it.
- R5. A spelling row is graded from the help text alone, so a capability anc found but could not validate with a safe
  probe still grades the spelling.

**Determinism and safety**

- R6. Two runs of the same tool binary read the same helps in the same order and produce the same rows: the read set is
  bounded by a probe count, never by elapsed time.
- R7. Every probe stays inside `CLAUDE.md` § Dogfooding Safety: a help-tree probe is `<a> [<b>] --help` with `--help`
  last; a validation probe keeps today's forms, `[path] --help <selector>` and, for a path at most one command deep,
  `[path] --version <selector>` (`json_output.rs` `validate_json_output`); a depth-2 path is validated with `--help`
  only, since a parser that shifts past an unknown option runs the leaf; no probe runs a bare subcommand, and no probe
  reaches a child of a command whose usage block names no command placeholder.

**Spec agreement**

- R8. The spec text states each capability row, each spelling row, and the reading rule before anc grades them; the spec
  PR merges to spec `dev` before its anc PR.

### Key Decisions

- K1. **Deterministic hybrid, no model in the grader.** (session-settled: user-directed — chosen over a model that reads
  `--help`: the leaderboard needs two runs to agree.) Governs R1, R6.
- K2. **A MUST grades the capability at any depth anc may safely read, whatever the option is called.**
  (session-settled: user-directed — chosen over a finite list for the MUST: a tool that ships the capability under
  another name loses a MUST an agent does not miss.) Governs R1, R3.
- K3. **The finite list becomes a separate SHOULD or MAY row for the conventional spelling.** (session-settled:
  user-directed — chosen over dropping the list: the conventional spelling still saves an agent a read.) Governs R4, R5.

### Scope Boundaries

- Split now (D2): `p2-must-output-flag` (group A), `p7-must-quiet` (group B), `p6-must-no-pager` (group C).
- Left alone: every other row in the inventory (KTD1 gives the rule and the per-row reasons).
- anc's subcommand parser is out of scope. It reads 7 of bun's 27 subcommands and 1 of wrangler's, so
  `bun audit --json  Output in JSON format` stays unread at any depth.
- The JSON-mode audits (`p2-must-json-errors`, `p4-should-json-error-output`, `p2-should-consistent-envelope`) keep
  their selector, read from canonical names at the top level and one level down (KTD6).
- `--output` keeps counting by name for the MUST even when its definition names a file, as curl's `-o, --output <file>`
  does today, because that row only reaches `skip` (KTD4).
- The site, the skill, and the spec repo are not edited by this plan's executor in this repo. U1, U5, and U7 run in the
  spec repo, and U10 is handed to agentnative-site-prime.

#### Deferred to Follow-Up Work

- `p5-must-force-yes` may later read definitions under any name that say they confirm without a prompt. No sampled tool
  moves (Inventory row), so it waits for a tool that would.
- `p7-should-limit` already says "or another option whose definition bounds the number of items returned"; anc could use
  the KTD3 recognizer for it in place of `COUNT_WORDED_FLAGS`.
- Parser coverage for bun's and wrangler's command lists.

### Open Questions

None. Each of D1 to D4 is decided on the evidence it cites.

- D1. **Spelling rows: one SHOULD per split MUST**, named `p2-should-output-flag-spelling`, `p7-should-quiet-spelling`,
  and `p6-should-no-pager-spelling`. One row per capability states one canonical list, the list U9's guard reads through
  that capability's constant. The aggregate `p6-may-standard-flag-names` would put three lists in one summary and tie
  the row to `p6-may-standard-names`, whose audit grades only subcommand verbs. The tier is SHOULD because the
  non-canonical outcome is `warn`, "behavior present, partially correct" (spec `principles/scoring.md`), which is how an
  unmet SHOULD reads; under flat tier weights the tier does not change a score. The cost is accepted: a spelling `warn`
  lowers any tool above 50, so git-cliff goes 79 → 78 (`-x, --context`) and sqlite-utils 69 → 68 (`--nl`), each for a
  JSON flag an agent has to read to find, which is what K3's row measures. No sampled tool crosses the floor downward,
  and U10 checks the registry tools at 70 (btm, fzf, vhs). The overlap with `p2-should-json-aliases` stays: that row
  asks for a boolean `--json` alias and this one for a conventional name on the flag that gives JSON, so a tool with
  neither misses two conventions.
- D2. **P2, P7 quiet, and P6 no-pager split now**, as groups A to C. B and C each move one sampled tool, both up (curl
  75 → 76, bat 82 → 83), and no sampled tool moves down. One spec minor and one registry rescore cover all three, where
  P2 alone would need a second of each.
- D3. **Quiet and no-pager read the top level only**, which narrows K2 for these two rows. A subcommand `--quiet` such
  as docker's `history -q, --quiet  Only show image IDs` selects IDs rather than suppressing noise, so it is a different
  capability, and `p6-must-global-flags` asks for a `--quiet` that propagates from the top level. No-pager's gate (#341)
  reads only the top-level help, and reading the tree for its credit would make every gated tool without a top-level
  `--no-pager` pay its whole tree. docker stays at 70.
- D4. **Spec 0.9.0, anc's next minor, and scorecard `schema_version` `0.10`.** A MUST's text changes, which the spec's
  `CONTRIBUTING.md` § Versioning policy makes a minor ("MINOR: MUST changes"). No scorecard field changes shape, and the
  scorecard already names the rules that graded it in `spec_version`, which becomes 0.9.0. A `0.11` would signal only
  what `spec_version` already signals, at the cost of a site `SUPPORTED_SCHEMA_VERSIONS` change.

### Assumptions

- gh 2.106.1 is the reference gh build for the stop condition; a later gh can add or move leaf flags.
- The sample's crawl approximates anc's subcommand parser with a script; U2 measures the probe counts with anc's own
  parser, and its numbers replace this plan's where they differ.
- The projected "after" statuses assume no safe probe validates JSON for a newly found capability, which holds for every
  sampled tool, because each answers `--help` and `--version` in text.

### Sources

- Real runs: dev anc `b0d8b80` (debug build), `anc audit --command <tool> --output json` from an empty directory with
  each tool's registry `audit_profile`, on 2026-12-10 against the installed tools listed under Score impact.
- `site:registry.yaml` and `site:scorecards/*.json` read from site `origin/dev` at `dde9b628`.
- Vendored spec 0.8.0 under `src/principles/spec/principles/`, `flag-names.md` in particular.
- `docs/solutions/best-practices/anc-reads-one-definition-per-help-line-run-a-plans-example-tool-before-quoting-its-verdict.md`
  and `docs/solutions/best-practices/read-flag-definitions-from-help-text-by-line-shape.md` (counter-tables, the
  evidence ladder).
- `spec:docs/plans/2026-10-29-2259-fix-anc-v0.7.0-spec-alignment-plan.md` (KTD1, KTD2, KTD4, KTD7, U20).
- PRs #341, #342, #343, all merged to `dev` on 2026-12-10.

---

## Planning Contract

### Inventory

Every audit that credits a requirement by a flag name or a phrase list. "Split" means a capability row plus a spelling
row; "leave" means no change. Scored means the behavioral layer, the only layer `score_pct` reads
(`spec:principles/scoring.md`).

| Area                  | Audit id (file)                                                                                                                                                                                           | Requirement ids                                | Spec text it reads                                                                                                                                                                                                                | What it credits today                                                                                                                           | Hybrid                                                                                                                                                                        |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Output format         | `p2-json-output` (`json_output.rs`, `output_flags.rs`)                                                                                                                                                    | `p2-must-output-flag`                          | "`--output` flag selects format with `json` and `jsonl` as canonical machine-readable values; … an output-format option under another name, such as `--format` or `--output-format`, meets this when its definition names `json`" | `--output`; `--format`/`--output-format` naming json; boolean `--json`/`--jsonl`; top level, then every top-level subcommand until one declares | **Split** (group A)                                                                                                                                                           |
| Output format, source | `p2-structured-output` (`source/rust/structured_output.rs`)                                                                                                                                               | `p2-must-output-flag`                          | same                                                                                                                                                                                                                              | source patterns, unscored                                                                                                                       | Leave: source layer                                                                                                                                                           |
| JSON aliases          | `p2-json-aliases` (`json_aliases.rs`)                                                                                                                                                                     | `p2-should-json-aliases`                       | "`--json` and `--jsonl` are accepted as aliases for `--output json` and `--output jsonl`"                                                                                                                                         | `--json`/`--jsonl` at the top level, value or not                                                                                               | Leave: already a spelling row                                                                                                                                                 |
| Version               | `p3-version` (`version.rs`)                                                                                                                                                                               | `p3-must-version`, `p3-should-version-short`   | "Top-level `--version` prints a non-empty version line and exits 0"; "A short version alias (`-V`, `-v`, or `-version`)"                                                                                                          | runs `--version`; letters by definition (#342)                                                                                                  | Leave: an agent calls `--version` without reading help, so the name is the capability; the short row is already a spelling row                                                |
| Color                 | `p6-no-color-behavioral` (`no_color.rs`), `p6-color-flag` (`color_flag.rs`)                                                                                                                               | `p6-must-no-color`, `p6-may-color-flag`        | "`NO_COLOR` and `TERM=dumb`"; "`--color auto\|always\|never`"                                                                                                                                                                     | ANSI under `NO_COLOR=1`; `--color` by name                                                                                                      | Leave: the MUST is an environment test, the MAY is a spelling row                                                                                                             |
| Pager                 | `p6-no-pager-behavioral` (`no_pager_behavioral.rs`)                                                                                                                                                       | `p6-must-no-pager`                             | "it supports `--no-pager` or respects `PAGER=\"\"`"                                                                                                                                                                               | gate: `pager` as a whole word (#341); credit: `--no-pager` at the top level                                                                     | **Split** (group C)                                                                                                                                                           |
| Pager, source         | `p6-no-pager` (`source/rust/no_pager.rs`)                                                                                                                                                                 | `p6-must-no-pager`                             | same                                                                                                                                                                                                                              | five pager names whole (#343), `no-pager` text                                                                                                  | Leave: source layer                                                                                                                                                           |
| Quiet                 | `p7-quiet` (`quiet.rs`)                                                                                                                                                                                   | `p7-must-quiet`                                | "A `--quiet` flag suppresses non-essential output"                                                                                                                                                                                | `--quiet`, `-q` by definition; top level                                                                                                        | **Split** (group B)                                                                                                                                                           |
| Verbose               | `p7-verbose` (`verbose_flag.rs`)                                                                                                                                                                          | `p7-should-verbose`                            | "A `--verbose` flag (or `-v` / `-vv`)"                                                                                                                                                                                            | names plus letter rule; top level                                                                                                               | Leave: SHOULD, its text is the spelling                                                                                                                                       |
| Limit                 | `p7-limit` (`limit_flag.rs`)                                                                                                                                                                              | `p7-should-limit`                              | "`--limit`, `--max-results`, or another option whose definition bounds the number of items returned"                                                                                                                              | names; `--max`/`--top` by description; every list-style trigger                                                                                 | Leave: SHOULD; deferred recognizer reuse                                                                                                                                      |
| Cursor                | `p7-cursor-pagination` (`cursor_pagination.rs`)                                                                                                                                                           | `p7-may-cursor-pagination`                     | "`--after`, `--before`, `--cursor`"                                                                                                                                                                                               | names; one list-style trigger                                                                                                                   | Leave: MAY, a spelling row                                                                                                                                                    |
| Timeout               | `p7-timeout-behavioral` (`timeout_behavioral.rs`); `p6-timeout` (`source/rust/timeout_flag.rs`)                                                                                                           | `p7-should-timeout`; `p6-must-timeout-network` | "`--timeout` … or a documented equivalent (`--deadline`, `--max-time`)"                                                                                                                                                           | names; long-running triggers; source text                                                                                                       | Leave: the SHOULD is not a MUST, the MUST is source layer                                                                                                                     |
| Force/yes             | `p5-force-yes` (`force_yes.rs`)                                                                                                                                                                           | `p5-must-force-yes`                            | "`--yes` and `--force` are the recommended names, and a documented flag under another name satisfies the requirement"                                                                                                             | `--force`, `--yes`, `-y`, `-f`; three described names; `[p5] confirm_flags`; every destructive top-level subcommand                             | Leave: the six sampled tools that fail (claude-code, deno, ollama, rclone, sqlite-utils, uv) declare no confirm flag under any name; their destructive commands do not prompt |
| Dry-run               | `p5-dry-run` (`project/dry_run.rs`)                                                                                                                                                                       | `p5-must-dry-run`                              | "A `--dry-run` flag is present on every write command"                                                                                                                                                                            | source substrings                                                                                                                               | Leave: project layer                                                                                                                                                          |
| Non-interactive       | `p1-non-interactive` (`non_interactive.rs`), `p1-flag-existence` (`flag_existence.rs`)                                                                                                                    | `p1-must-no-interactive`                       | "When stdin is not a TTY or `--no-interactive` is set, every blocking-input surface … resolves"                                                                                                                                   | three gates: bare run, usage on bare, or one of nine flags                                                                                      | Leave: the row grades behavior; every sampled tool passes or skips through a bare-run gate                                                                                    |
| Help aliases          | `p3-about-long-about` (`about_long_about.rs`), help reader (`runner/help_probe/flags/header.rs`, #261)                                                                                                    | `p3-should-about-long-about`                   | none names a help alias                                                                                                                                                                                                           | no row credits a help alias name; anc spawns `--help`, and `-h` once                                                                            | Leave: nothing to split; the tree in KTD2 probes `--help` only                                                                                                                |
| Other names           | `p8-install-all`, `p2-raw-flag`, `p2-more-formats`, `p3-examples-subcommand`, `p1-rich-tui`, `p2-schema-print`; source `p6-global-flags`, `p1-env-flags-source`, `p1-headless-auth`, `p7-output-clamping` | their MAY, SHOULD, or source rows              | each names its flag                                                                                                                                                                                                               | names                                                                                                                                           | Leave: MAY or SHOULD spelling rows, or source layer                                                                                                                           |

### Key Technical Decisions

- KTD1. **Split a MUST only when it is scored, its spec text asks for a named flag, and an agent reaches the capability
  by reading `--help`.** Applied in the Inventory: P2 output, P7 quiet, and P6 no-pager split. Version stays, because an
  agent probes `--version` blind; non-interactive stays, because its row grades behavior through three gates; force-yes
  stays until a tool would move; SHOULD and MAY rows that name a flag are already spelling rows. Inherits K2 and K3
  (session-settled: user-directed); governs R1, R4.
- KTD2. **One bounded, shared help tree, read once per run through the runner cache.** Depth: the top-level help, every
  top-level subcommand as today, then breadth-first in help order each listed child of a depth-1 command, which is two
  levels below the top. Bound: at most 256 depth-2 helps per run, counted, never timed (R6). A help is read only when
  its run ended `Ok`; a timeout, a signal, or a spawn error counts as a help that did not answer and is neither read nor
  expanded. This is P2's rule today (`json_output.rs`, the subcommand loop), and the tree replaces that loop. It differs
  on purpose from `subcommand_help::probe_help`, which keeps a timed-out help's partial output, because partial output
  depends on the machine (R6); `probe_help`'s callers are unchanged. A depth-1 command is expanded only when its help
  ran `Ok`, differs from the top-level help and from its parent's (the echo guard), and its usage block names a command
  placeholder (`<command>`, `COMMAND`, `[command]`, `<subcommand>`, case-insensitive). The usage block is every line
  from a `usage` heading, in any case and with or without a colon, to the first blank line after its first usage line:
  gh prints a bare `USAGE` heading over `gh auth <command> [flags]`, cobra prints `rclone config [flags]` and
  `rclone config [command]` on two lines, and `go help` and `npm help` put a blank line between the heading and the
  usage. The usage block, not the whole help, because a description can name `<command>`. The guard keeps
  `bun run [flags] <file or script>` from receiving `<script> --help`. `should_skip` applies at every level. The walk is
  lazy: each audit pulls helps in breadth-first order through the runner cache and stops at its answer, so a row settled
  by the top-level help reads no deeper, and the budget and did-not-answer counts cover what that audit read. Every
  probe is `<a> <b> --help`, sequential, with the existing 5-second timeout, because `adopt_orphans`
  (`src/runner/mod.rs`) kills every other child of anc after each probe, so parallel probes would kill each other. A row
  that runs out of budget before finding the capability is graded on what it read and says so in its evidence. Evidence
  and measured cost are under Depth bound below. Governs R3, R6, R7.
- KTD3. **A definition says it provides a capability when the first sentence of its description opens with that
  capability's phrase.** Matching reuses `flag_meaning::names_any` (whole words, case-insensitive, `…` admits up to two
  words, #342). Each capability is one constant holding its canonical names (today's list, unchanged, letters under
  `flag-names.md` § Single letters) and its opening phrases. The rule per capability, with counter-tables, is under
  Recognition rules below. Opening phrases, not phrases anywhere: anywhere-matching credited gh's
  `--jq expression  Filter JSON output using a jq expression`, rclone's
  `--no-output  If set, don't output the JSON result`, and ripgrep's
  `-c, --count  This flag suppresses normal output and shows the number of lines …`. One exception: no-pager's credit
  phrases match anywhere in the description, because a value flag documents its off value after its purpose (bat's
  `--paging`); the spec states the exception beside the rule (U7). Governs R1.
- KTD4. **The capability row's credit is a superset of today's.** Canonical names count by name exactly as they do now,
  `--output` included even where it names a file, so no row moves down (R2). Chosen over requiring every canonical value
  flag to name json, which would move curl, docker, and git-cliff from `skip` to `opt_out`. Governs R2.
- KTD5. **A spelling row is existential and graded from the help text: pass when any definition that provides the
  capability uses a canonical name.** For P2, a canonical name counts toward the spelling only when its definition names
  json or it is a boolean `--json`/`--jsonl`, so curl's file `--output` earns no spelling credit and its spelling row is
  `n_a`. Each spelling row is its own audit (`p2-output-flag-spelling`, `p7-quiet-spelling`, `p6-no-pager-spelling`,
  following D1's ids), which reads the same help tree through the runner cache and covers only its spelling requirement.
  Not a second row of the MUST's audit through `AuditResult.row_statuses` (the `p3-version` pattern): `fan_out_per_row`
  (`src/scorecard/mod.rs`) clones the whole result into each covered row and replaces only its status, and
  `AuditStatus::Pass` carries no text, so a spelling `pass` could not name its definition, and a MUST that passes
  through `[p2] json_probe` would print the probe's mitigation prose on the spelling row. Applicability is prose `if:`
  rather than an antecedent, because the antecedent table would turn the spelling row to `skip` whenever the MUST is
  `skip` (R5). Chosen over "every definition is canonical", which forfeits early exit and reads all 221 of gh's helps.
  Governs R4, R5.
- KTD6. **The JSON-mode audits keep their canonical selector.** `output_flags::json_mode` picks a selector from
  canonical names only. A field-list `--json fields` gives anc no value to pass, so gh's `p2-must-json-errors`,
  `p4-should-json-error-output`, and `p2-should-consistent-envelope` stay `skip`. `p2-must-schema-print` follows its
  antecedent from `n_a` to `skip` when the MUST moves from `opt_out` to `skip`. Governs R2.
- KTD7. **Spec text first, re-vendored, then graded.** Each group's spec PR states the rows and the reading rule
  (`spec:principles/flag-names.md` gains a "Definitions under other names" section with its own example table), merges
  to spec `dev`, and is vendored into `src/principles/spec/` by the anc PR (`scripts/sync-spec.sh`). The registry is
  generated from that frontmatter (`build.rs`), so a requirement id exists in anc only once the spec carries it. This is
  the spec-alignment plan's KTD1 and KTD2. Governs R8.

### Depth bound

Measured on 2026-12-10, from an empty directory, with `NO_COLOR=1 TERM=dumb COLUMNS=80 PAGER=cat` as anc's runner sets
them. The crawl used a script that approximates anc's subcommand parser; the gh and anc counts match anc's own evidence
(35 subcommands read for gh).

| Tool                | Depth-1 helps | Depth-2 helps, raw | Depth-2 helps, echo guard | Note                                                                   |
| ------------------- | ------------: | -----------------: | ------------------------: | ---------------------------------------------------------------------- |
| gh 2.106.1          |            35 |                185 |                       185 | the largest guarded tree in the sample                                 |
| docker 29.8.2       |            51 |                 95 |                        95 |                                                                        |
| xr 4.10.0           |            66 |                 81 |                        81 |                                                                        |
| uv 0.13.13          |            22 |                 39 |                        39 |                                                                        |
| rclone 1.76.1       |            55 |                 37 |                        37 |                                                                        |
| claude-code 2.1.345 |            33 |                562 |                        34 | 545 of 596 raw helps repeat the top-level help                         |
| codex 0.175.0       |            28 |                173 |                        33 |                                                                        |
| deno 2.9.9          |            46 |                 24 |                        24 |                                                                        |
| bird 0.2.0          |            29 |                  8 |                         8 |                                                                        |
| anc (this repo)     |             3 |                  4 |                         4 | `emit coverage-matrix`, `emit schema`, `skill install`, `skill update` |

- **gh's cost.** 221 helps read sequentially take 14.1 s of gh spawn time (64 ms each); dev anc audits gh in 2.72 s (43
  MB peak) today, reading 36 helps for P2. In breadth-first help order the first definition under another name is help
  41, `gh auth status` (`--json fields  Output JSON with the specified fields`), and the first canonical one is help
  104, `gh project close` (`--format string  Output format: {json}`). Both rows stop at help 104, because the MUST looks
  for a canonical name first (U4): 68 helps more than today, about 4.4 s of spawn time. A tool with no JSON pays its
  whole tree, at most 256 depth-2 helps (about 16 s at gh's rate).
- **The self-audit.** dev anc audits this repository in 3.04 s (27 MB) at 100. anc's top-level help declares a boolean
  `--json`, so both P2 rows settle on the top-level help and the walk reads no depth-2 help. The full tree has 4 depth-2
  helps; a crawl reads all 8 of its helps in 44 ms; the self-audit's cost stays the source layer
  (`tests/common/self_audit.rs`).
- **The budget.** 256 covers every sampled tool with 71 helps to spare over gh. The 5-second probe timeout bounds a hung
  help; a timed-out help is not expanded.
- **The command-placeholder guard.** 87 of the 88 sampled command groups with children name a placeholder anywhere in
  their help; deno's `deploy` is the one it skips. The crawl matched the whole help; U2 re-measures the count with the
  usage-block rule KTD2 sets, and its number replaces this one.

### Recognition rules

Each capability is a constant in a new `capability.rs` beside `flag_meaning.rs`: its canonical names, its opening
phrases, and its exclusions. A definition provides the capability when it declares a canonical name (letters by
`flag-names.md`), or the first sentence of its description (up to the first `.` or `;`) opens with an opening phrase and
passes the exclusions. Group A builds the shared reader and the P2 constant; groups B and C add their constants.

**P2, JSON output (group A).** Opening phrase: the first word is `output`, `outputs`, `print`, `prints`, `emit`,
`emits`, `display`, or `displays`, or the first two words are `json`/`jsonl`/`ndjson` followed by `output`, `format`, or
`mode`; and the first sentence names `json`, `jsonl`, `ndjson`, or `JSON Lines` as a word. Exclusions: a `.json`
filename (`package.json`) names no format, and a first sentence that names `log`, `logs`, or `logging` describes
diagnostics. A value-taking flag counts on its description: `--json fields` says it outputs JSON, and the field list is
its value. Over the 31-tool crawl this credits definitions under other names in 6 tools (dust, gh, git-cliff, gitleaks,
sqlite-utils, xr) and rejects every other definition that mentions JSON; the table holds each tool's line.

| Help line                                                                       | Tool                                      | Verdict         | Why                                                                                                                        |
| ------------------------------------------------------------------------------- | ----------------------------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `--json fields  Output JSON with the specified fields`                          | gh 2.106.1, `pr list`                     | credits         | opens with `Output`, names JSON                                                                                            |
| `-j, --output-json  Output the directory tree as json …`                        | dust 1.2.8                                | credits         | same                                                                                                                       |
| `-f, --report-format string  output format (json, csv, junit, sarif, template)` | gitleaks 8.30.1                           | credits         | same                                                                                                                       |
| `-x, --context  Prints changelog context as JSON`                               | git-cliff 2.14.2                          | credits         | opens with `Prints`                                                                                                        |
| `--nl  Output newline-delimited JSON`                                           | sqlite-utils 4.2.2                        | credits         | opens with `Output`                                                                                                        |
| `--format string  Output format: {json}`                                        | gh 2.106.1, `project close` and 19 others | credits by name | canonical `--format` naming json                                                                                           |
| `--all  Output all schemas as a single JSON document`                           | xr 4.10.0, `schema`                       | credits         | opens with `Output`; xr passes by name already                                                                             |
| `--json[=true\|false]  Read workflow inputs as JSON via STDIN`                  | gh 2.106.1, `workflow run`                | no              | anc parses `[=true\|false]` as a value, and a `--json` that takes a value does not count by name (KTD4); opens with `Read` |
| `-q, --jq expression  Filter JSON output using a jq expression`                 | gh 2.106.1                                | no              | opens with `Filter`                                                                                                        |
| `-t, --template string  Format JSON output using a Go template`                 | gh 2.106.1                                | no              | opens with `Format`                                                                                                        |
| `--no-output  If set, don't output the JSON result`                             | rclone 1.76.1                             | no              | opens with `If`                                                                                                            |
| `--json string  Input JSON - use instead of key=value args`                     | rclone 1.76.1                             | no              | opens with `Input`; takes a value, so not canonical                                                                        |
| `--metafile=<val>  Write a JSON file with metadata about the build`             | bun 1.4.5, `build`                        | no              | `Write` is not an opening verb                                                                                             |
| `--save  Save to package.json (true by default)`                                | bun 1.4.5, `add`                          | no              | a filename                                                                                                                 |
| `--json-output  Print logs in json format to be parsable`                       | cargo-binstall 1.29.0                     | no              | names logs                                                                                                                 |
| `-C, --color-output  colorize JSON output`                                      | jq 1.8.2                                  | no              | opens with `colorize`                                                                                                      |
| `--available  Include uninstalled marketplace plugins in the JSON output`       | codex 0.175.0                             | no              | opens with `Include`                                                                                                       |
| `--nl  Expect newline-delimited JSON`                                           | sqlite-utils 4.2.2, `insert`              | no              | opens with `Expect`: the input format                                                                                      |

**P7, quiet (group B).** Opening phrases: `quiet`, `quiet mode`, `silent mode`, `suppress output`,
`suppress all output`, `suppresses output`, `suppress … output`, `less output`, `reduce output`, `only print errors`,
`do not print anything`.

| Help line                                                                                               | Tool                  | Verdict | Why                                                            |
| ------------------------------------------------------------------------------------------------------- | --------------------- | ------- | -------------------------------------------------------------- |
| `-s, --silent  Silent mode`                                                                             | curl 8.23.0           | credits | opens with `silent mode`                                       |
| `--silent  Suppress output during installation`                                                         | bun 1.4.5, `x`        | credits | opens with `suppress output` (one level down, unread under D3) |
| `--silent[=true\|false]  Do not print the response body`                                                | gh 2.106.1, `api`     | no      | suppresses the data, not the noise                             |
| `-c, --count  This flag suppresses normal output and shows the number of lines …`                       | ripgrep 16.0.0        | no      | opens with `This`                                              |
| `--disable-warning=<val>  Silence specific process warnings by code or type`                            | bun 1.4.5             | no      | `silence` is not an opening phrase                             |
| `--progress string  Set type of progress output ("auto", "none", "plain", "quiet", "rawjson", "tty") …` | docker 29.8.2, `bake` | no      | opens with `Set`                                               |

**P6, no-pager (group C).** The pager gate is unchanged (#341). Credit phrases, matched anywhere in the description
because a value flag documents its off value after its purpose: `no pager`, `disable … pager`, `disables … pager`,
`disable … paging`, `disables … paging`, `never … page`, `without … pager`, `do not … pager`.

| Help line                                                                                      | Tool       | Verdict | Why                                |
| ---------------------------------------------------------------------------------------------- | ---------- | ------- | ---------------------------------- |
| `--paging <when>  Specify when to use the pager. To disable the pager, use '--paging=never' …` | bat 0.27.0 | credits | `disable … pager`                  |
| `-p, --plain  … When '-p' is used twice ('-pp'), it also disables automatic paging`            | bat 0.27.0 | credits | `disables … paging`; true of `-pp` |
| `-p, --pager  display with pager`                                                              | glow       | no      | turns paging on                    |

A rule ships only with its counter-table pinned as unit tests, real lines first, and observed failing against the
previous rule, as `read-flag-definitions-from-help-text-by-line-shape.md` requires.

### Row evidence

What each new status says, so a maintainer reading text output and an agent reading `evidence` both learn what anc read
and what would change the row. The tool lines are real (gh 2.106.1, gitleaks 8.30.1, docker 29.8.2); U4's tests hold
each wording. gh's MUST `skip` names its canonical `--format` on `project close`, in today's canonical wording, because
the MUST looks for a canonical name first (U4).

| Row and status                                                        | Evidence                                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| MUST `skip`, a definition under another name                          | `` `--help` declares `-f, --report-format`, whose definition says it outputs JSON ("output format (json, csv, junit, sarif, template)"), and anc runs its safe probes only on the conventional spellings; declare a read-only call that prints JSON in .anc.toml [p2] json_probe for anc to run and check it ``                                       |
| MUST `skip`, a canonical flag (today's wording plus the same pointer) | `` `--format` is declared in `ps --help`, but no safe probe printed JSON (--help and --version override output flags in most CLIs); declare a read-only call that prints JSON in .anc.toml [p2] json_probe for anc to run and check it ``                                                                                                             |
| MUST `opt_out`, a gh-sized tree with no JSON definition               | `` no option definition in --help, in the --help of the 35 subcommands read, or in the --help of the 185 commands below them outputs JSON: --output, a --format or --output-format whose definition names json, --json or --jsonl, or an option whose definition opens by saying it outputs JSON; a flag named only in a usage line does not count `` |
| MUST `opt_out`, limit reached                                         | the same, reading `in the --help of the first 256 of the 300 commands below them (anc reads at most 256)`                                                                                                                                                                                                                                             |
| Any row, helps that did not answer                                    | the evidence above, ending `; 2 helps did not answer and were not read`                                                                                                                                                                                                                                                                               |
| Spelling `pass`                                                       | `` `gh project close --help` declares `--format string  Output format: {json}`, a conventional spelling ``                                                                                                                                                                                                                                            |
| Spelling `warn`                                                       | `` `gitleaks --help` declares `-f, --report-format`, which outputs JSON under another name; the conventional spellings are `--output json`, a `--format` or `--output-format` whose definition names json, and a boolean `--json` or `--jsonl` ``                                                                                                     |
| Spelling `n_a`                                                        | `no option definition anc read outputs JSON, so there is no spelling to grade`                                                                                                                                                                                                                                                                        |

The `json_probe` pointer names the remedy README § The settings already documents for a `skip`: a declared read-only
call that anc runs instead of guessing. It stays prose in `evidence`; the `config_hint` carrier is for warnings (`0.9`),
and a `skip` is not one.

### Registry and spec

Ids below are D1's.

| Group | Spec change (`spec:principles/…`)                                                                                                                                        | New requirement id               | Counter tests (`src/principles/registry.rs`)         |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------- | ---------------------------------------------------- |
| A     | `p2-structured-parseable-output.md`: `p2-must-output-flag` summary and MUST bullet reworded (U1); new SHOULD; `flag-names.md` new section; `last-revised` bumped on both | `p2-should-output-flag-spelling` | `registry_size_matches_spec` 60 → 61; Should 22 → 23 |
| B     | `p7-bounded-high-signal-responses.md`: `p7-must-quiet` reworded; new SHOULD                                                                                              | `p7-should-quiet-spelling`       | 61 → 62; Should 23 → 24                              |
| C     | `p6-composable-predictable-command-structure.md`: `p6-must-no-pager` reworded; new SHOULD; `flag-names.md`: the no-pager exception                                       | `p6-should-no-pager-spelling`    | 62 → 63; Should 24 → 25                              |

Each anc PR re-vendors the spec (`scripts/sync-spec.sh`), bumps both counter tests and the summary prose in
`docs/coverage-matrix.md`, adds the new id to the covering audit's `covers()`, and regenerates `docs/coverage-matrix.md`
and `coverage/matrix.json` with `anc emit coverage-matrix` (checked by `anc emit coverage-matrix --check` and
`test_emit_coverage_matrix_drift_check_passes_on_committed_artifacts`). Requirement ids are reworded, never
re-identified (spec-alignment KTD4).

The scorecard shape does not change: a new requirement is one more row in `results`, and `coverage_summary` counts it.
`SCHEMA_VERSION` stays `0.10` (D4); `spec_version` becomes the re-vendored tag. Each anc PR's `## Changelog` lists the
rows that move, under `### Changed` for the capability rows and `### Added` for the spelling rows.

### Score impact

`score_pct` is the flat-weighted behavioral ratio in `spec:principles/scoring.md`; the before column is measured with
dev anc, and the after column applies this plan's rules to each tool's crawled help and recomputes the formula, which
reproduces every before score exactly. A spelling row in the denominator is a bonus only relative to its capability row:
it is `n_a` without the capability, so a tool without JSON is unchanged and a conventionally spelled tool gains a `pass`
row. A tool that spells it otherwise gains a `warn` row: a net gain where its MUST moves up from `opt_out` (dust, gh's
depth, gitleaks), a net loss where its MUST already counted a canonical name (git-cliff, sqlite-utils).

**Group A, P2 only** (31 installed registry tools; ast-grep is excluded because `sg` on this machine is shadow-utils'
`newgrp`):

| Tool                                                                                               |      Before |     After | Moves                                                                                         |
| -------------------------------------------------------------------------------------------------- | ----------: | --------: | --------------------------------------------------------------------------------------------- |
| gh                                                                                                 |          69 |        72 | MUST `opt_out` → `skip`; spelling `pass` (`project close --format`); **crosses the floor up** |
| dust                                                                                               |          75 |        77 | MUST `opt_out` → `skip`; spelling `warn`                                                      |
| gitleaks                                                                                           |          73 |        75 | MUST `opt_out` → `skip`; spelling `warn`                                                      |
| git-cliff                                                                                          |          79 |        78 | spelling `warn` (`-x, --context` is its only JSON flag)                                       |
| sqlite-utils                                                                                       |          69 |        68 | spelling `warn` (`--nl`)                                                                      |
| claude-code, codex                                                                                 |          68 |        69 | spelling `pass`                                                                               |
| deno                                                                                               |          67 |        68 | spelling `pass`                                                                               |
| docker, rclone, uv                                                                                 |          70 |        71 | spelling `pass`                                                                               |
| ollama                                                                                             |          66 |        67 | spelling `pass`                                                                               |
| qmd                                                                                                |          64 |        65 | spelling `pass`                                                                               |
| ripgrep                                                                                            |          78 |        79 | spelling `pass`                                                                               |
| yq                                                                                                 |          74 |        75 | spelling `pass`                                                                               |
| anc, bird, xr                                                                                      | 100, 99, 96 | unchanged | spelling `pass`                                                                               |
| actionlint, bat, bun, cargo-binstall, curl, fd, git, glow, jq, pandoc, shellcheck, typst, wrangler |             | unchanged | no JSON definition, or none anc reads                                                         |

Without the spelling row, depth alone already moves gh to 71: `project close --format` and 19 other `--format`
definitions naming json meet today's name list two levels down.

**Groups B and C**, quiet at the top level, add: curl 75 → 76 (quiet `warn` → `pass` on `-s, --silent  Silent mode`,
spelling `warn`); bat 82 → 83 (no-pager `warn` → `pass` on `--paging`, spelling `warn`). Every tool that passes quiet
today gains a quiet spelling `pass`: cargo-binstall 73 → 74, fd 82 → 83, pandoc 73 → 74, and, with group A, deno 67 →
69, ripgrep 78 → 80, uv 70 → 72; xr 96 → 97 with a no-pager spelling `pass` as well; anc and bird stay. With quiet read
below the top level (the depth D3 declines), docker also moves 70 → 73 on subcommand `--quiet` definitions such as
`history -q, --quiet  Only show image IDs`.

**Floor crossings across the registry.** The 97 committed site scorecards are all anc 0.8.0, schema `0.10`;
`p2-must-output-flag` is `opt_out` on 51, `skip` on 42, and `pass` on 4. One added `pass` row lifts a tool at 69 with 34
scored rows to 70, and one added `warn` row can drop a tool at 70 to 69 (33 scored rows: 23/33 rounds to 70, 23.5/34 to
69). In the sample only gh crosses, upward. Outside the sample, the tools at 69 (cmake, doggo, gemini, rsync, trivy) and
at 70 (btm, fzf, vhs) are the ones to check at rescore; trivy (`p2` `pass`) gains a spelling `pass`, and doggo and
gemini (`p2` `skip`) do if their JSON flag is canonical.

**What the site rescores.** Every registry tool, with the released anc, because the spelling rows add a row to every
tool with a JSON flag; plus the coverage page from `coverage/matrix.json` and the principle pages from the re-vendored
spec (U10).

### Calls made while this question was held

| Call | What it decided                                                                                                                                                                                                                | Hybrid                                                                                                                                                                                |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #342 | a short version letter counts when its description has a display verb (`print`, `show`, `display`, `report`, `output`) at most two words before "version", or names "version number", "version information", or "version info" | **Keeps.** Version rows are left alone (KTD1), and the bounded gap it added to `names_any` is what P7's `suppress … output` uses                                                      |
| #341 | `p6-must-no-pager`'s gate counts `pager` only as a whole word, so `MANPAGER` and `--nopager` do not trigger it                                                                                                                 | **Keeps.** Group C changes the credit, not the gate. A `--nopager` whose description says it disables the pager is credited by KTD3 and triggers the gate through its own description |
| #343 | the Rust source pager audit matches its five names whole                                                                                                                                                                       | **Keeps.** Source rows are unscored and outside the hybrid                                                                                                                            |

### U20 under the hybrid

U20 in the spec-alignment plan fails anc's suite when an audit credits a long flag name the vendored spec text never
names. Under the hybrid it changes shape:

- **It applies to the canonical-name lists.** Each capability constant's canonical names are the names its spelling row
  grades and the names its capability row counts by name, and both rows' spec text states them. The guard reads them
  through the capability constant, the accessor U20's step 1 asks for, and checks them against the spelling
  requirement's summary.
- **Opening phrases are not checked against spec text.** The spec states the reading rule in `flag-names.md`; the phrase
  lists are anc's reading of it, guarded by their counter-table tests, as `Meaning.words` are today.
- **Rows left alone keep U20's original form**, single letters exempt and pending items on its exception list.
- **It lands after group A** (U9), so P2's names are already in the new spelling requirement's text when it first runs.

### High-Level Technical Design

Directional only; names are illustrative.

```mermaid
flowchart TB
  T[top-level --help] --> D1[each top-level subcommand --help]
  D1 --> G{expand? Ok, not an echo, names a command placeholder}
  G -->|yes, budget left| D2[each listed child: a b --help]
  G -->|no| R
  D2 --> R[help tree, cached in BinaryRunner]
  R --> C[capability constant: canonical names + opening phrases]
  C --> M[MUST row: credited anywhere read? validate with safe probes]
  R --> S[spelling audit, its own row: any credited definition under a canonical name?]
  C --> S
  M -->|found, unvalidated| SK[skip]
  M -->|not found| OO[opt_out]
  S --> P[pass / warn / n_a]
```

### Risks

| Risk                                                                                                                                                                                                                                                                              | Mitigation                                                                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A depth-2 child is a script name, not a subcommand, and `--help` reaches it as an argument                                                                                                                                                                                        | KTD2's placeholder guard; a fixture whose `run` lists scripts under `Commands:` with usage `<script>` asserts no depth-2 probe                                                                                                                               |
| An opening phrase credits a definition that means something else                                                                                                                                                                                                                  | each rule's counter-table, real lines first; a corpus render of credited definitions read before merge                                                                                                                                                       |
| gh's tree grows past 256 depth-2 helps                                                                                                                                                                                                                                            | evidence names the budget; U2's test pins gh-sized trees; the budget is one constant                                                                                                                                                                         |
| A tool lists user scripts or tasks as children of a depth-1 command whose usage line names `<command>` (`npm run` prints `npm run <command> [-- <args>]`), so `<a> <script> --help` runs a user script with `--help` as its argument                                              | the tree expands only names anc's subcommand parser lists, and `npm run --help` lists none; a name list of runner verbs (`run`, `exec`, `x`) is not added, because gh's `run` group holds `run list --json fields`; U2's fixture pins the listed-script case |
| A newly found capability validates with a safe probe, so `p2-must-schema-print` becomes graded and can fail                                                                                                                                                                       | the sample shows none; the rescore lists any row that moves from `n_a`                                                                                                                                                                                       |
| A spelling `warn` turns `anc audit`'s exit 0 into exit 1 for a tool with no other warning, which flips a CI gate on exit 0                                                                                                                                                        | the anc PR's changelog says so; in the sample every tool with a spelling `warn` already exits 1 on other warnings, and anc's own spelling row passes                                                                                                         |
| A help that times out on one machine and not on another changes the read set, so two runs differ                                                                                                                                                                                  | the 5-second timeout is today's; evidence counts the helps that did not answer (U2), so the two scorecards show why                                                                                                                                          |
| Audit time on gh grows from 2.7 s to about 7 s, and a tool with no JSON and a gh-sized tree pays about 16 s; the worst case is 256 helps at the tool's own per-help cost, about 135 s for a Python CLI at sqlite-utils' 0.53 s per help (no sampled slow tool has a depth-2 tree) | measured in U4 and reported in its PR; the 256-help budget caps the worst case                                                                                                                                                                               |
| Every depth-2 help hangs: the budget counts helps and never times the walk (R6), so 256 helps at the 5-second probe timeout take about 21 minutes; 10 hung helps measured 50 s on #362                                                                                            | no sampled tool hangs a help; a total time bound would be its own decision, against R6's count-not-time choice                                                                                                                                               |
| An `opt_out` read from a walk the budget cut, or with helps that did not answer, keeps `high` confidence, as P2's depth-1 `opt_out` does on dev                                                                                                                                   | the evidence names the cut and the unanswered helps; A2b sets `medium` for such an `opt_out`, since U3 reads the same tree                                                                                                                                   |
| `p2-may-more-formats` reads only the top-level help, so it reports no `--output` or `--format` flag on a tool whose MUST row names one below the top (gh at depth 2; docker, deno, codex, uv and rclone at depth 1 on dev)                                                        | A2b has `p2-may-more-formats` read the same help tree as the MUST                                                                                                                                                                                            |
| `[path] --version <selector>` runs a depth-1 leaf whose hand-rolled parser shifts past unknown options, as on dev; #362's review reproduced it at depth 2 against a leaf that logged an irreversible action                                                                       | depth-2 validation runs `--help` only (R7); depth 1 keeps dev's form, which cobra, clap, click, argparse, commander, and Go `flag` reject                                                                                                                    |
| The tree sends up to 256 `--help` probes to depth-2 commands, and a leaf whose parser ignores `--help` runs                                                                                                                                                                       | `--help` is last (R7), and only a command whose usage block names a command placeholder has its children read; dev's depth-1 `--help` probes carry the same exposure                                                                                         |
| `usage_heading` and `usage_block` read gh's colon-less `USAGE` heading differently from `usage_tool_name`, so two readers of one block disagree                                                                                                                                   | moving `usage_tool_name` onto `usage_block` changes tool-name reading for every audit, so it is its own change after A2a                                                                                                                                     |

---

## Implementation Units

| U-ID | Title                         | Repo, files                                                                                                                                                     | Depends on          |
| ---- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| U1   | P2 spec text and spelling row | spec: `principles/p2-structured-parseable-output.md`, `principles/flag-names.md`                                                                                | none                |
| U2   | Bounded help tree             | `src/audits/behavioral/subcommand_help.rs`, `src/runner/help_probe/`                                                                                            | none                |
| U3   | Capability reader             | `src/audits/behavioral/capability.rs` (new), `output_flags.rs`                                                                                                  | none                |
| U4   | P2 split                      | `json_output.rs`, `output_flag_spelling.rs`, `src/principles/spec/`, `registry.rs`, `docs/coverage-matrix.md`, `coverage/matrix.json`, `README.md`, `CLAUDE.md` | U1 merged, U2, U3   |
| U5   | P7 spec text                  | spec: `principles/p7-bounded-high-signal-responses.md`                                                                                                          | U1 merged           |
| U6   | P7 split                      | `quiet.rs`, `quiet_spelling.rs`, spec re-vendor, registry, matrix                                                                                               | U4, U5 merged       |
| U7   | P6 spec text                  | spec: `principles/p6-composable-predictable-command-structure.md`, `principles/flag-names.md`                                                                   | U1 merged           |
| U8   | P6 split                      | `no_pager_behavioral.rs`, `no_pager_spelling.rs`, spec re-vendor, registry, matrix                                                                              | U4, U7 merged       |
| U9   | U20 guard, reshaped           | `src/principles/matrix.rs`, the behavioral audits that credit long names, a test, `.github/pull_request_template.md`                                            | U4                  |
| U10  | Site sync and rescore         | site (handed to agentnative-site-prime)                                                                                                                         | anc release with U4 |

### PR A1: spec, P2

Waits on: nothing.

### U1. P2 spec text and spelling row

- **Goal:** the spec states P2's capability MUST, its spelling SHOULD, and the reading rule.
- **Requirements:** R1, R4, R8; KTD3, KTD5, KTD7.
- **Files:** `spec:principles/p2-structured-parseable-output.md`, `spec:principles/flag-names.md`. The changelog entry
  goes in the spec PR body's `## Changelog`; the spec release builds `CHANGELOG.md` from it.
- **Approach:** reword `p2-must-output-flag`: "The CLI offers at least one machine-readable output format, `json` or
  `jsonl`, selected by an option whose `--help` definition says it outputs JSON, on the top-level command or a
  subcommand up to two levels below it. `--output` with `json` and `jsonl` values is the canonical spelling; `text` is
  the default human-facing form." Add `p2-should-output-flag-spelling` (SHOULD,
  `applicability: {if: "the CLI offers a JSON output mode"}`, the prose form `p7-should-limit` uses): "The option that
  selects JSON is spelled `--output` with `json` and `jsonl` values, a `--format` or `--output-format` whose definition
  names `json`, or a boolean `--json` or `--jsonl`." In `flag-names.md`, add "Definitions under other names": a
  capability requirement is met by a definition whose description's first sentence says it provides the capability, with
  a verdict table drawn from the P2 counter-table above. Bump `last-revised` (UTC) on both files.
- **Test expectation:** none here; the spec repo's own gates apply (`RELEASES.md` pre-cut checklist).
- **Verification:** the spec PR names its anc PR in Linked audit review, and every Example tool in the new table gets
  the stated verdict in a dev anc run attached to the anc PR.

### PR A2: anc, P2

U2 ships first as its own PR, A2a (branch `feat/p2-output-depth`): it reads today's name list two levels down, which
the current spec text allows, and moves gh from 69 to 71 on depth alone. U3 and U4 ship as A2b, which moves the help
tree into `src/audits/behavioral/help_tree.rs` as U3 adds its reader, since the tree takes `subcommand_help.rs` past
the 200-line refactor trigger.

Waits on (A2b): PR A1 merged to spec `dev`.

### U2. Bounded help tree

- **Goal:** one read of up to two subcommand levels, shared by every audit that asks, in a fixed order and within a
  probe budget.
- **Requirements:** R3, R6, R7; KTD2.
- **Files:** `src/audits/behavioral/subcommand_help.rs`, `src/runner/help_probe/mod.rs`; tests in both, plus a fixture
  under `tests/fixtures/`.
- **Approach:** extend `subcommand_help` with a breadth-first reader that walks top-level subcommands (as
  `probe_subcommands` does), then each depth-1 command's listed children, through `BinaryRunner::run` so the cache
  shares every spawn. Expansion rules, the read rule, budget, and order are KTD2's. Return each help with its command
  path, whether the budget cut the walk, and how many helps did not answer (any `RunStatus` but `Ok`), so a row's
  evidence can say why two machines read different sets. The tree replaces P2's own subcommand loop in `json_output.rs`
  and keeps its `Ok`-only rule; `probe_subcommands` and `probe_help` keep theirs for their callers. The placeholder
  check reads the usage block only (KTD2), with a reader beside `help_probe::usage_tool_name`; U2 reports the 31-tool
  count of expanded groups under that rule in its PR. The walk is lazy (KTD2): an audit stops pulling helps at its
  answer.
- **Execution note:** write the runner-style fixture test first and observe it failing against a reader without the
  placeholder guard.
- **Test scenarios:**
  - A three-level fixture: the walk reads top, each depth-1 command, then children in help order, and never a third
    level.
  - A depth-1 command whose help repeats the top-level help is not expanded.
  - A `run` command listing scripts under `Commands:` with usage `run [flags] <script>` is not expanded: no
    `run <script> --help` spawn.
  - A fixture with 300 depth-2 children stops at 256 and reports the cut.
  - `help`, `completion`, `completions`, `complete` are skipped at depth 2.
  - Two walks of one fixture return identical paths in identical order.
  - Every spawn's last argument is `--help` (assert on the runner's cache keys).
  - A depth-2 help that times out is neither read nor expanded, and the walk reports it as not answering.
  - A depth-1 command whose usage line is `run [flags] <script>` and whose description says
    `Run a <command> from package.json` is not expanded: the guard reads the usage block only.
  - Built from real helps: gh 2.106.1 `auth --help` (a bare `USAGE` heading over `gh auth <command> [flags]`) expands,
    rclone 1.76.1 `config --help` (`rclone config [flags]` then `rclone config [command]`) expands, and a `Usage:`
    heading followed by a blank line and then `go <command> [arguments]`, as `go help` prints, expands.
  - P2 run through the tree reads the same top-level and depth-1 helps as today's loop on every fixture under
    `tests/fixtures/help/` (the regression contract for the loop it replaces).
- **Verification:** the walker drained over anc's own tree yields the 4 depth-2 paths, and `anc audit .` from the repo
  root reads no depth-2 help, because the top-level `--json` settles both P2 rows; its wall time stays within 0.2 s of
  `dev`'s on the same machine.

### U3. Capability reader

- **Goal:** one constant per capability and one function that says which definitions in a help provide it.
- **Requirements:** R1, R2; KTD3, KTD4.
- **Files:** a new `src/audits/behavioral/capability.rs`, beside `flag_meaning.rs` (711 lines before its tests, past the
  200-line refactor trigger), using its `names_any`; `src/audits/behavioral/output_flags.rs`.
- **Approach:** a constant holds canonical names (for P2, references to today's `VALUE_FLAGS`, `NAMED_VALUE_FLAGS`, and
  `JSON_ALIASES` statics in `output_flags.rs`, not copies, so `output_flags::declared` and the reader read one list),
  opening phrases, and exclusions; the reader returns each crediting definition with its spelling and whether that
  spelling is canonical. P2's rule is the one under Recognition rules. `output_flags::declared` keeps its behavior for
  the JSON-mode audits (KTD6).
- **Test scenarios:**
  - Every "credits" row of the P2 counter-table credits, and every "no" row does not; each is a real line with its tool
    and version in the test name or comment.
  - A canonical `--output <FILE>` still counts for the MUST and does not count toward the spelling.
  - `--json fields` credits, with no selector.
  - The rule observed failing against an anywhere-match variant on the gh `--jq` and rclone `--no-output` rows.
- **Verification:** a render of every crediting definition over `tests/fixtures/help/` diffs against `dev` with only the
  expected additions.

### U4. P2 split

- **Goal:** `p2-must-output-flag` grades the capability over the bounded tree, and `p2-should-output-flag-spelling`
  grades the spelling.
- **Requirements:** R1 to R6, R8; KTD2 to KTD7.
- **Files:** `src/audits/behavioral/json_output.rs`, a new `src/audits/behavioral/output_flag_spelling.rs` (the spelling
  audit), `src/audits/behavioral/mod.rs` (catalog), `src/principles/spec/` (re-vendored), `src/principles/registry.rs`
  (counter tests), `docs/coverage-matrix.md`, `coverage/matrix.json`, `README.md` and `CLAUDE.md` where they quote the
  accepted set or § Dogfooding Safety's probe rule (`rg -n 'output-format|Safe probing' README.md CLAUDE.md docs/`). In
  `README.md` that includes § The settings' `json_probe` paragraph, which states the contract this unit changes ("A
  `--json` that takes a value, such as a field list, is not the alias"; "the row stays `opt_out`" when no listed flag is
  declared), and the self-audit sample's summary line (`70 audits: 60 pass, …`), which gains the spelling row.
- **Approach:** `p2-json-output` walks U2's tree for today's canonical names first and validates every selector in the
  first help that declares one, as `validate_json_output` does today (`[path] --help <selector>`, then `--version`), so
  every definition today's row credits keeps its result (R2). Only when no help in the tree declares a canonical name
  does it credit the first definition under another name, such as `--json fields` or `-f, --report-format`; anc runs no
  probe on it, so the row is `skip`, and a `[p2] json_probe` declaration still takes over. The spelling audit (KTD5),
  registered beside `p2-json-output` in the behavioral catalog with `covers() == ["p2-should-output-flag-spelling"]`,
  reads the same tree through the runner cache until a canonical crediting definition or the end of the tree, and never
  reads `[p2] json_probe`. It stays out of `SUPPRESSION_TABLE`, as `p2-json-output` does. Each status's evidence follows
  Row evidence in the Planning Contract.
- **Test scenarios:**
  - A fixture whose JSON flag is two levels down: MUST `skip`, evidence names the path.
  - A top-level option credited under another name listed before a canonical `--output` that validates: MUST `pass`, as
    today.
  - The same fixture with the flag renamed to `--output json` at the top: MUST as today, spelling `pass`.
  - A fixture with only `--report-format <F>  output format (json, csv)`: spelling `warn`, evidence names the canonical
    spellings.
  - A fixture with no JSON definition: MUST `opt_out` with today's wording plus the depth read, spelling `n_a`.
  - A fixture with 300 depth-2 children and no JSON: the `opt_out` evidence names the 256-help limit.
  - Each Row evidence example appears verbatim in a test against its fixture, the `json_probe` pointer included.
  - `p2-must-schema-print` is `skip` when the MUST is `skip`.
  - A `[p2] json_probe` that prints JSON on a tool whose only JSON definition is `--report-format`: MUST `pass` with the
    probe's mitigation prose, spelling `warn` with no probe prose.
  - A `[p2] json_probe` on a tool with no JSON definition: MUST `opt_out` as today, spelling `n_a`.
  - Under each `--audit-profile` category, the spelling audit is suppressed exactly when `p2-json-output` is.
  - A tool whose top-level `--help` does not run: spelling `skip` with today's "could not run --help" wording, as the
    MUST.
  - The tests at `json_output.rs` lines 479, 499, 535, and 680 change on purpose (a value-taking `--json` whose
    definition says it outputs JSON credits; the `skip` gains the `json_probe` pointer; the `opt_out` names the depth
    read), and each change is named in the PR body. Every other P2 test keeps its status and its wording, as does
    `tests/anc_toml_settings_integration.rs`; `tests/readme_scorecard_sample.rs` forces the README sample update.
  - The coverage-matrix drift test passes on the regenerated artifacts.
- **Verification:** gh 2.106.1 scores 72 with `p2-must-output-flag` `skip` and the spelling row `pass`; the 31-tool
  sample matches the Score impact table, each tool counted only when both runs produced a scorecard; `anc audit .` stays
  at 100; `gtime -f '%e s %M KB'` on gh and on the slowest-help tools in the sample (sqlite-utils, qmd, deno) before and
  after, reported in the PR body. The PR's `## Changelog` says that a spelling `warn` makes `anc audit` exit 1 for a
  tool with no other warning (`src/scorecard/exit.rs`: exit 1 on any Warn).

### PR BC1: spec, P7 quiet and P6 no-pager

Waits on: PR A1 merged (it carries the `flag-names.md` section this text cites). It carries U5 and U7, since D2 splits
both groups.

### U5. P7 spec text

- **Goal:** the spec states quiet's capability MUST and its spelling SHOULD.
- **Requirements:** R1, R4, R8.
- **Files:** `spec:principles/p7-bounded-high-signal-responses.md`.
- **Approach:** reword `p7-must-quiet` to "an option whose `--help` definition says it suppresses non-essential output,
  in the top-level help; `--quiet` is the canonical spelling"; add `p7-should-quiet-spelling`.
- **Test expectation:** none; spec gates apply.
- **Verification:** curl 8.23.0 gets `pass` on the MUST and `warn` on the spelling in the anc PR's attached run.

### U7. P6 spec text

- **Goal:** the spec states no-pager's capability MUST and its spelling SHOULD.
- **Requirements:** R1, R4, R8.
- **Files:** `spec:principles/p6-composable-predictable-command-structure.md`, `spec:principles/flag-names.md`.
- **Approach:** reword `p6-must-no-pager` to "it offers an option in its top-level help whose definition says it
  disables the pager, or respects `PAGER=\"\"`; `--no-pager` is the canonical spelling"; add
  `p6-should-no-pager-spelling`. In `flag-names.md` § Definitions under other names, state the no-pager exception: its
  credit phrases match anywhere in the description, because a value flag documents its off value after its purpose.
- **Test expectation:** none; spec gates apply.
- **Verification:** bat 0.27.0 gets `pass` on the MUST and `warn` on the spelling in the anc PR's attached run.

### PR BC2: anc, P7 quiet and P6 no-pager

Waits on: PR A2 merged; PR BC1 merged to spec `dev`.

### U6. P7 split

- **Goal:** `p7-must-quiet` credits `--silent  Silent mode`, and the spelling row grades `--quiet`.
- **Requirements:** R1, R2, R4, R5; KTD1, KTD3, KTD5.
- **Files:** `src/audits/behavioral/quiet.rs`, re-vendored spec, `registry.rs`, coverage artifacts.
- **Approach:** add the quiet constant (references to today's `QUIET_FLAGS` and `QUIET` meaning as canonical names, plus
  the opening phrases); read the top level only (D3). The spelling row is its own audit, `p7-quiet-spelling` in
  `quiet_spelling.rs`, built as U4 builds P2's.
- **Test scenarios:** every P7 counter-table row; `-q` still needs its definition; a `--no-quiet` definition does not
  credit.
- **Verification:** curl 75 → 76; every sampled tool that passes quiet today gains a spelling `pass` and nothing else
  moves.

### U8. P6 split

- **Goal:** `p6-must-no-pager` credits `--paging <when>`, and the spelling row grades `--no-pager`.
- **Requirements:** R1, R2, R4, R5; KTD1, KTD3, KTD5.
- **Files:** `src/audits/behavioral/no_pager_behavioral.rs`, re-vendored spec, `registry.rs`, coverage artifacts.
- **Approach:** keep the gate as #341 left it; add the no-pager constant and its credit phrases, read at the top level
  (D3). The spelling row is its own audit, `p6-no-pager-spelling` in `no_pager_spelling.rs`, built as U4 builds P2's,
  and is `n_a` whenever the gate does not fire.
- **Test scenarios:** every P6 counter-table row; a fixture `--nopager  Do not use a pager` definition credits through
  `do not … pager` and triggers the gate through its description; `MANPAGER` alone still does not trigger it.
- **Verification:** bat 82 → 83; the gate's existing tests pass unchanged.

### PR D: anc, U20

Waits on: PR A2 merged.

### U9. U20 guard, reshaped

- **Goal:** anc's suite fails when an audit credits a long flag name its requirement's text never names: the whole of
  the spec-alignment plan's U20, which is blocked on this plan.
- **Requirements:** R8; spec-alignment KTD7.
- **Files:** `src/principles/matrix.rs`, a test beside it, `.github/pull_request_template.md`, and the behavioral audits
  the Inventory leaves alone that credit long names (`p2-json-aliases`, `p6-color-flag`, `p7-verbose`, `p7-limit`,
  `p7-cursor-pagination`, `p7-timeout-behavioral`, `p5-force-yes`, `p1-flag-existence`, and the behavioral audits in the
  Other names row), each declaring its accepted names through the one accessor.
- **Approach:** U20's approach with the shape under "U20 under the hybrid": the capability constants are checked against
  their spelling requirements, and every other audit's accepted names against its own requirement, single letters
  exempt; the coverage matrix renders each list from the same accessor. The spec-alignment plan's U20 entry is closed by
  that plan's owner when this unit merges.
- **Test scenarios:**
  - A capability constant holding a long name absent from its spelling requirement's text fails, naming the constant,
    the name, the requirement, and the two ways to clear it.
  - The same name on the exception list with its pending item passes.
  - Every capability constant passes against the re-vendored spec.
  - A left-alone audit holding a long name its requirement's text never names fails the same way.
- **Verification:** the pre-push gate passes, and the coverage matrix shows each requirement's accepted names.

### U10. Site sync and rescore

- **Goal:** anc.dev shows the new rows and the rescored registry.
- **Requirements:** R8.
- **Files:** none in this repo; agentnative-site-prime owns `site:scripts/sync-spec.sh`,
  `site:scripts/sync-coverage-matrix.sh`, and the registry rescore; D4 leaves `SUPPORTED_SCHEMA_VERSIONS` alone.
- **Approach:** hand off by `SendMessage` once anc releases with U4: the spec tag, the anc version, the new ids, the
  expected crossings (gh up), and the tools to check at 69 and 70. The order on the site: vendor the spec tag first,
  then the coverage matrix, then commit the rescored scorecards, so no page renders a row id its vendored spec lacks.
- **Test expectation:** none here; the site's own gates apply.
- **Verification:** gh's scorecard on anc.dev shows 72 and a badge.

---

## Verification Contract

| Gate                                                                                                 | Command                                                                                                                                                                                                                  | Units                  |
| ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------- |
| Pre-push (fmt, clippy `-Dwarnings`, tests default and `web`, MSRV, cargo-deny, Windows cross-clippy) | `timeout -s INT -k 30 1500 git push` through `scripts/hooks/pre-push`                                                                                                                                                    | U2, U3, U4, U6, U8, U9 |
| Coverage-matrix drift                                                                                | `anc emit coverage-matrix --check`                                                                                                                                                                                       | U4, U6, U8, U9         |
| Registry counters                                                                                    | `cargo test -- registry_size_matches_spec level_counts_match_spec`                                                                                                                                                       | U4, U6, U8             |
| gh verdict                                                                                           | `anc audit --command gh --output json \| jaq '{s: .badge.score_pct, r: [.results[] \| select(.id \| startswith("p2-must-output-flag") or startswith("p2-should-output-flag-spelling")) \| {id, status}]}'` on gh 2.106.1 | U4                     |
| Sample before/after                                                                                  | the 31-tool batch from an empty directory with each tool's registry profile; expected moves written down first; a tool counts only when both sides produced a scorecard                                                  | U4, U6, U8             |
| Self-audit                                                                                           | `anc audit .` and `gtime -f '%e s %M KB'` against `dev`                                                                                                                                                                  | U2, U4                 |
| Spec gates                                                                                           | the spec repo's pre-push and `RELEASES.md` checklist                                                                                                                                                                     | U1, U5, U7             |

## Definition of Done

- Every unit's Verification holds, and every new test was observed failing against the code before its change, with the
  failure quoted in its PR.
- gh 2.106.1 scores 72 with group A's build, and no sampled tool moves differently from the Score impact table without
  an explanation in the PR body.
- Each anc PR body's `## Changelog` lists the rows that move; the spec PR names its anc PR.
- No probe in any new test or fixture takes a form R7 does not allow.
- Abandoned experiments and scratch measurement scripts are not in any diff.

## DX Review

`/plan-devex-review`, one round, mode DX POLISH: the brief fixes the scope (a plan, no new flag or verb), so the review
makes each touchpoint of the existing contract land and adds no surface. Run unattended; each choice below is the
reviewer's, from the evidence cited, and the questions only Brett can answer are D1 to D4.

### Developer persona

```text
TARGET DEVELOPER PERSONA
Who:       a CLI maintainer running `anc audit` mid-refactor, and an AI agent reading `anc audit --output json`
           (co-primary, PRODUCT.md § Audience); CI integrators second
Context:   their tool scores under the 70 floor, or one row reads wrong, and they know their tool has the capability
Tolerance: one run and one read of the row; a row that names no next step loses them
Expects:   the row says where anc looked, what it found, and what would change the verdict
```

### Developer perspective

I maintain gh. I run `anc audit --command gh` and get 69, one point short of the badge. The row that costs the point
says no option definition "in the --help of the 35 subcommands read" declares `--output`, `--format`, or `--json`.
`gh pr list --json number` is how agents get JSON out of gh. The README's `json_probe` paragraph tells me a `--json`
that takes a field list "is not the alias" and that a probe never stands in for the flag, so the only fix the docs leave
me is renaming a flag scripts already call. With this plan, the same run takes about 7 s, scores 72, and the MUST row
says `--format` is declared in `project close --help`, two levels down, that no safe probe printed JSON, and points me
at `json_probe`. The spelling row passes on the same definition. My agent reads the same two rows, with stable ids, and
has nothing to change.

(Today's half is observed: dev anc `b0d8b80` on gh 2.106.1 and README § The settings. The planned half is the plan's Row
evidence and Score impact, not yet run.)

### Competitive DX benchmark

The clock: anc installed, the maintainer runs one audit of their own tool and reads the rows for one capability, until
they know whether anc found it, where, and what would change the verdict.

| Tool                   | Start → result                                                         | Time, evidence type                                                           | DX choice                                                                                                        | Source                                                                                                                                   |
| ---------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| OpenSSF Scorecard      | `scorecard --repo=…` → per-check score, reason, and a remediation link | not measured; reported                                                        | each row carries REASON and a DOCUMENTATION/REMEDIATION link; JSON carries remediation per probe, none on a pass | [ossf/scorecard README](https://github.com/ossf/scorecard), [docs/checks.md](https://github.com/ossf/scorecard/blob/main/docs/checks.md) |
| Lighthouse             | run → per-audit score, description with a "Learn more" link, `details` | not measured; reported                                                        | the link lives in the description markdown; `details` holds the items found                                      | [understanding-results.md](https://github.com/GoogleChrome/lighthouse/blob/main/docs/understanding-results.md)                           |
| anc today, gh          | `anc audit --command gh` → `p2-must-output-flag` `opt_out`             | 2.7 s run, observed; never resolves without renaming the flag                 | evidence names what was read, not what anc missed                                                                | dev anc `b0d8b80`                                                                                                                        |
| anc with this plan, gh | same → MUST `skip` naming `project close --format`, spelling `pass`    | about 7 s run (estimated at the measured 64 ms per help); under 2 min to read | evidence names the path, the definition, and the `json_probe` remedy                                             | Row evidence                                                                                                                             |

Target: Champion, under 2 minutes from the run to knowing what to change (reviewer's choice; the run is seconds and the
answer sits in one row). A per-row docs link like Scorecard's is a shape change and stays out (NOT in scope).

### Magical moment

The maintainer sees anc find their JSON option two levels down, or under a name of their own: gh's MUST names
`project close --help`, and gitleaks' says
`` `--help` declares `-f, --report-format`, whose definition says it outputs JSON ``. Vehicle: the MUST row's evidence
and the existing text-mode badge hint when the score crosses 70; both exist, and U4 writes the evidence. Chosen over a
new "found at" JSON field, which changes the scorecard's shape.

### Developer journey

| Stage       | Developer does                                                            | Friction found                                                                             | Status                                                        |
| ----------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| Discover    | reads their score on anc.dev or the README                                | none from this plan                                                                        | ok                                                            |
| Install     | `brew install brettdavies/tap/agentnative` or `cargo install agentnative` | none from this plan                                                                        | ok                                                            |
| Hello world | `anc audit --command <tool>`                                              | gh takes about 4 s longer; a Python CLI with a big tree and no JSON could take about 135 s | risk recorded, measured in U4                                 |
| Real usage  | reads the P2 rows, fixes a spelling `warn`                                | the `warn` must say what to add                                                            | fixed: Row evidence                                           |
| Debug       | a `skip` it cannot clear                                                  | no evidence names `json_probe`; README says a field-list `--json` never counts             | fixed: Row evidence pointer, U4 rewrites the README paragraph |
| Upgrade     | reruns after anc's release; CI gates on exit 0                            | a new `warn` row exits 1                                                                   | fixed: U4 changelog line, Risks row                           |

### First-time developer report

```text
Persona: gh maintainer, anc installed, first audit of gh
T+0:00  anc audit --command gh                 → 69%, p2-must-output-flag opt_out ("35 subcommands read")
T+0:30  opens README § The settings            → "A --json that takes a value ... is not the alias"
T+1:30  stuck: the only fix the docs name is a rename of --json
With the plan:
T+0:00  anc audit --command gh                 → 72%, badge hint
T+0:10  MUST skip: names project close --format and .anc.toml [p2] json_probe
T+1:00  declares a read-only json_probe call and reruns, or stops satisfied: the row is not scored
```

Addressed: the README contradiction (U4 Files), the missing remedy (Row evidence). The probe call a gh maintainer would
declare is theirs to choose; the plan does not name one, because no gh call was run to show it is read-only and offline.

### Decisions this review made

| #   | Finding, evidence                                                                                                           | Choice                                                                                            | Where                  |
| --- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ---------------------- |
| X1  | A MUST `skip` on a definition anc cannot check names no remedy; README § The settings documents `json_probe` as that remedy | evidence ends with the `json_probe` pointer, on today's canonical `skip` too                      | Row evidence, U4       |
| X2  | README's `json_probe` paragraph states the contract U4 changes; the self-audit sample's count changes                       | U4 rewrites both                                                                                  | U4 Files               |
| X3  | the spelling `warn` and the limit-reached `opt_out` had no wording                                                          | example evidence per status, pinned by tests                                                      | Row evidence, U4 tests |
| X4  | `src/scorecard/exit.rs` exits 1 on any Warn                                                                                 | changelog line; Risks row                                                                         | U4 Verification, Risks |
| X5  | per-help cost runs from 5 ms (anc) to 528 ms (sqlite-utils); a count-bounded walk has no time bound                         | keep 256 (it covers every sampled tree; 128 cuts gh's), state the worst case, time the slow tools | Risks, U4 Verification |
| X6  | a help that does not answer drops out of the read set silently today (`probe_subcommands`)                                  | U2 counts them; evidence names the count                                                          | U2, Row evidence       |

### NOT in scope

- A per-row docs URL or structured "found at" field: both change the scorecard's shape, which D4's recommendation keeps.
- A progress line during long audits: a new output surface the brief does not name.
- A time bound on the walk: it would make verdicts depend on the machine (R6).

### What already exists

- `[p2] json_probe` (README § The settings): the remedy every P2 `skip` points to.
- `noting_near_miss` and `near_miss_note` (`json_output.rs`): the opt_out evidence's per-subcommand notes, kept.
- `row_statuses` (`version.rs`): one audit, two rows; not used for the spelling rows, whose evidence differs from the
  MUST's (KTD5).
- `config_hint` (`0.9`): the carrier for a warning a setting clears; not used here, because the spelling `warn` has no
  setting that clears it.

## DX Review Scorecard

```text
+====================================================================+
|              DX PLAN REVIEW — SCORECARD                            |
+====================================================================+
| Dimension            | Score  | Prior  | Trend                     |
|----------------------|--------|--------|---------------------------|
| Getting Started      | 8/10   | 9/10   | not comparable: other plan|
| API/CLI/SDK          | 8/10   | 9/10   | not comparable: other plan|
| Error Messages       | 8/10   | 9/10   | not comparable: other plan|
| Documentation        | 8/10   | 9/10   | not comparable: other plan|
| Upgrade Path         | 8/10   | 9/10   | not comparable: other plan|
| Dev Environment      | 8/10   | 8/10   | not comparable: other plan|
| Community            | 8/10   | 8/10   | not comparable: other plan|
| DX Measurement       | 8/10   | 8/10   | not comparable: other plan|
+--------------------------------------------------------------------+
| TTHW                 | never → under 2 min (gh: run plus one row) |
| Competitive Rank     | Champion (estimated)                        |
| Magical Moment       | designed via the MUST row's evidence        |
| Product Type         | CLI Tool                                    |
| Mode                 | POLISH                                      |
| Overall DX           | 6/10 → 8/10                                 |
+====================================================================+
| DX PRINCIPLE COVERAGE                                              |
| Zero Friction      | covered (no new setup)                        |
| Learn by Doing     | covered (Row evidence examples are real)      |
| Fight Uncertainty  | covered (X1, X3, X6)                          |
| Opinionated + Escape Hatches | covered (json_probe)                |
| Code in Context    | covered (gh, gitleaks, docker lines)          |
| Magical Moments    | covered                                       |
| Agents Are Users   | covered (ids stable, shape unchanged)         |
+====================================================================+
```

Pass scores before → after: Getting Started 8 → 8; API/CLI 8 → 8; Error Messages 5 → 8 (X1, X3, X6); Documentation 6 → 8
(X2); Upgrade Path 6 → 8 (X4); Dev Environment 7 → 8 (X5, X6); Community 8 → 8; DX Measurement 6 → 8 (U4 timing, the gh
stop condition). Prior scores are the 2026-11-04 review of another plan. What keeps each from 10: no docs link per row,
and the worst-case audit time is bounded only by the count.

Error path matrix (agent-ready-v1); a row's evidence is its error surface, and the channel is the row status plus
`anc audit`'s exit code:

| Path                              | Class      | what      | fix                     | recovery         | code          | context      | trace             | redaction | channel   |
| --------------------------------- | ---------- | --------- | ----------------------- | ---------------- | ------------- | ------------ | ----------------- | --------- | --------- |
| MUST `skip`, unchecked definition | finding    | pass      | pass (X1)               | N/A: nothing ran | pass (row id) | pass         | N/A               | pass      | pass      |
| spelling `warn`                   | finding    | pass      | pass (X3)               | N/A              | pass          | pass         | N/A               | pass      | pass (X4) |
| MUST `opt_out`, limit reached     | finding    | pass      | pass: add a JSON option | N/A              | pass          | pass (X3)    | N/A               | pass      | pass      |
| a help that does not answer       | unexpected | pass (X6) | N/A: the tool's help    | N/A              | pass          | pass (count) | N/A: no anc fault | pass      | pass      |

No CAP4 or CAP6 finding remains. Outside voice: disabled by `codex_reviews`, recorded as skipped.

**UNRESOLVED DECISIONS:** none from this review; D1 to D4 are Brett's and sit with agentnative-cli-prime.

## Eng Review

`/plan-eng-review`, one round, mode FULL_REVIEW. Run unattended: each choice below is the reviewer's, from the evidence
cited, and is already applied in the sections it names. D1 to D4 stay Brett's and are unchanged.

### Scope Challenge

- **What already exists.** `subcommand_help` (`probe_subcommands`, `probe_help`, `should_skip`), the `BinaryRunner`
  cache, `flag_meaning::names_any`, the `output_flags` statics, `validate_json_output`, `[p2] json_probe`,
  `usage_tool_name`, and `SUPPRESSION_TABLE`. The plan reuses each; nothing is rebuilt.
- **Minimum change.** Group A alone moves gh across the floor. Groups B and C wait on D2, the only feature cut, which is
  Brett's; this review proposes no other cut.
- **Complexity.** About 18 changed anc files (estimated) across PRs A2, BC2, and D, plus 4 spec files, and 3 new audits.
  The gate trips.
- **Structure (`plan-eng-review-structure`).** Smaller arrangement, the recommended option: groups B and C ship as one
  spec PR (BC1) and one anc PR (BC2), 5 PRs in place of 7, with the same features, contracts, and tests. Their audit
  files are disjoint, and both spec units edit `p6-composable-predictable-command-structure.md`, so one spec PR avoids a
  rebase between them. Scope record: feature answers none (D2 open with Brett); structure B, the reviewer's choice;
  accepted scope groups A to C, U20, and the site hand-off; pending remedies none.
- **Search check.** No new architectural pattern, infrastructure, or concurrency: the tree is a sequential,
  count-bounded breadth-first walk over the existing cache. No search was needed.
- **TODOS.md.** The repository has none; no TODO is proposed.
- **Distribution.** No new artifact; the existing release carries the change.
- **Result.** Scope accepted as-is; the smaller arrangement keeps the scope.

### Reality rows

- **premise-table.** 14 premises, 12 with receipts: `fan_out_per_row` clones a result per covered row
  (`src/scorecard/mod.rs:809`); `AuditStatus::Pass` carries no text (`src/types.rs:14`); `pass_row_evidence` composes
  Pass evidence from `pass_evidence` and mitigation (`src/scorecard/mod.rs:454`); P2's loop skips any status but `Ok`
  (`src/audits/behavioral/json_output.rs:124`); `probe_help` keeps timeout and crash output
  (`src/audits/behavioral/subcommand_help.rs:61`); validation probes put the selector after `--help` or `--version`
  (`json_output.rs:195`); `usage_tool_name` reads the usage line (`src/runner/help_probe/mod.rs:355`); no split audit is
  in `SUPPRESSION_TABLE` (`src/principles/registry.rs:211`); audience counts `Warn` among four signal audits
  (`src/scorecard/audience.rs:30`); exit 1 on any Warn (`src/scorecard/exit.rs`); gh's tree sizes and stop positions
  (crawl, Depth bound); the before scores (dev anc runs, Sources). Unverified: the placeholder count under the
  usage-block rule (U2 re-measures) and how anc's parser reads bun's and wrangler's lists beyond the counts quoted.
  `unverified=2`.
- **already-done.** `git log origin/dev --since=2026-12-08` on the named files shows #341, #342, #345, #351, #353; the
  plan already accounts for each.
- **surface-check.** One finding: the Verification Contract ran `cargo test` with two test names, which cargo rejects
  (`Usage: cargo test [OPTIONS] [TESTNAME] [-- [ARGS]...]`); now `cargo test -- <name> <name>`. `anc audit --command`,
  `anc emit coverage-matrix --check`, `scripts/sync-spec.sh`, and `gtime` exist.
- **binding-decisions.** `gstack-decision-search --scope branch --recent 50` returns only web-audit decisions; none bear
  on this plan. K1 to K3 are kept.
- **numbers.** Measured numbers name their run (Sources, Depth bound, Score impact); estimates say "about"; U4
  re-measures gh, the sample, and the slow-help tools before its gate.
- **deferred-asks.** No linked issue.
- **pr-count.** No `.gstack/ship-policy.json`, so one PR per wave. The plan has 3 anc PRs and 2 spec PRs; KTD7 requires
  each spec PR to merge before its anc PR, so the split is forced, and BC1 and BC2 replace four PRs.

```text
REALITY: premise-table pass 14 premises, unverified=2 src/scorecard/mod.rs:809
REALITY: already-done pass #341 #342 #345 #351 #353 accounted src/audits/behavioral/json_output.rs:124
REALITY: surface-check finding cargo test takes one TESTNAME, fixed in the Verification Contract docs/plans/2026-12-10-2218-feat-flag-capability-detection-plan.md:730
REALITY: binding-decisions pass no branch decision bears on this plan src/principles/registry.rs:211
REALITY: numbers pass measured numbers name their run, estimates labeled src/scorecard/exit.rs:1
REALITY: deferred-asks pass no linked issue docs/plans/2026-12-10-2218-feat-flag-capability-detection-plan.md:1
REALITY: pr-count pass 5 PRs, spec-first order forced by KTD7 src/principles/spec/VERSION:1
```

### Findings and decisions

| ID  | Section      | Finding (severity, confidence, evidence)                                                                                                                                                                                                                                                                                            | Choice                                                                                                                                  | Where                 |
| --- | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------------- |
| E1  | Architecture | P1, 9/10. `fan_out_per_row` (`src/scorecard/mod.rs:809`) clones a result's `pass_evidence` and `mitigation` into every covered row and replaces only the status, and `Pass` has no text: a spelling `pass` could not name its definition, and a MUST passing through `json_probe` would print the probe's prose on the spelling row | each spelling row is its own audit reading the shared tree; rejected: clearing evidence on override, widening `row_statuses` (86 sites) | KTD5, U4, U6, U8      |
| E2  | Architecture | P2, 9/10. P2 walks subcommands with its own loop (`json_output.rs:124`, `Ok` only) beside `probe_help` (`subcommand_help.rs:61`, keeps timeout output); two walkers with two rules                                                                                                                                                  | the tree replaces P2's loop and keeps the `Ok`-only rule for R6; `probe_help`'s callers unchanged                                       | KTD2, U2              |
| E3  | Architecture | P2, 8/10. R7 said `--help` is always last, but validation probes `[path] --help <selector>` (`json_output.rs:195`)                                                                                                                                                                                                                  | R7 names both probe forms                                                                                                               | R7                    |
| E4  | Architecture | P2, 7/10. The placeholder guard matched the whole help, so a description naming `<command>` would expand a non-group; the 87 of 88 count used that match                                                                                                                                                                            | the guard reads the usage block only; U2 re-measures the count                                                                          | KTD2, U2, Depth bound |
| E5  | Architecture | P3, 8/10. A site page could render a new row id before the site vendors the spec that defines it                                                                                                                                                                                                                                    | U10 orders spec vendor, matrix, then scorecards                                                                                         | U10                   |
| C1  | Code quality | P2, 8/10. U3 restated `VALUE_FLAGS`, `NAMED_VALUE_FLAGS`, `JSON_ALIASES` as canonical names, inviting a second hand-synced list                                                                                                                                                                                                     | the constant references the `output_flags` statics                                                                                      | U3, U6                |
| C2  | Code quality | P2, 8/10. `flag_meaning.rs` is 711 lines before its tests, past the 200-line refactor trigger                                                                                                                                                                                                                                       | the reader goes in a new `capability.rs`                                                                                                | U3, Recognition rules |
| G1  | Tests        | `json_probe` with a non-canonical JSON flag had no test, and it is where E1 bites                                                                                                                                                                                                                                                   | U4 test: MUST `pass`, spelling `warn`, no probe prose                                                                                   | U4                    |
| G2  | Tests        | `json_probe` with no JSON definition                                                                                                                                                                                                                                                                                                | U4 test: MUST `opt_out`, spelling `n_a`                                                                                                 | U4                    |
| G3  | Tests        | the spelling audit's suppression and its own failure path                                                                                                                                                                                                                                                                           | U4 tests: suppression parity with `p2-json-output`; top-level help fails → `skip`                                                       | U4                    |
| G4  | Tests        | no regression contract for the replaced loop and the P2 tests whose wording changes                                                                                                                                                                                                                                                 | U2 test: same helps read as today's loop; U4 names the four tests that change and holds the rest                                        | U2, U4                |
| G5  | Tests        | the usage-block guard had no test                                                                                                                                                                                                                                                                                                   | U2 test with a description naming `<command>`                                                                                           | U2                    |
| S1  | Reality      | `cargo test a b` is not a valid invocation                                                                                                                                                                                                                                                                                          | `cargo test -- a b`                                                                                                                     | Verification Contract |
| A1  | Info         | audience: the new audits are not signal audits, and a MUST moving `opt_out` → `skip` is not a Warn; curl's quiet `warn` → `pass` keeps it `agent-optimized` (dev anc run: 1 signal warn today, 0 after)                                                                                                                             | no change                                                                                                                               | none                  |
| R1  | Risk         | 5/10. A tool that lists user scripts as children of a depth-1 command whose usage names `<command>` (`npm run <command> [-- <args>]`)                                                                                                                                                                                               | Risks row; no runner-verb name list, because gh's `run` group is real                                                                   | Risks                 |

Approval readiness: PASS. E1 to E5, C1, C2, G1 to G5, and S1 are the reviewer's choices in an unattended slot, recorded
here with their evidence; no row waits on Brett. D1 to D4 are the plan's open questions and unchanged by this review.

### Two shapes considered

The capability reading could live in each audit, each walking its own subcommands, or in one tree plus one reader that
every split audit calls. The plan keeps the second: one walker means one read rule, one budget, and one placeholder
guard, and the runner cache makes the second audit's reads free. The per-audit shape repeats E2's two-rule problem three
times.

### Test coverage

```text
NEW PATH                                         TEST
help tree (U2)
 ├─ depth-1 read, Ok only ────────────────────── same helps as today's loop [G4]
 ├─ echo guard ───────────────────────────────── echo fixture
 ├─ usage-block placeholder guard ────────────── run <script> fixture; description names <command> [G5]
 ├─ 256 budget ───────────────────────────────── 300-child fixture
 ├─ timeout → not answering ──────────────────── timeout fixture
 └─ --help last ──────────────────────────────── runner cache keys
capability reader (U3)
 ├─ canonical names (referenced statics) ─────── --output <FILE> case [C1]
 ├─ opening phrases ──────────────────────────── each counter-table row, real lines
 └─ exclusions ───────────────────────────────── package.json, logs rows
P2 MUST (U4)
 ├─ depth-2 definition, unvalidated → skip ───── two-levels-down fixture
 ├─ json_probe takes over ────────────────────── G1, G2
 └─ opt_out at the limit ─────────────────────── 300-child fixture
spelling audit (U4)
 ├─ pass / warn / n_a ────────────────────────── fixtures, Row evidence verbatim
 ├─ never reads json_probe ───────────────────── G1
 ├─ top-level help fails → skip ──────────────── G3
 └─ suppressed with p2-json-output ───────────── G3
real artifacts ────────────────────────────────── gh run, 31-tool sample, self-audit (Verification Contract)
```

The QA test plan is at
`~/.gstack/projects/brettdavies-agentnative-cli/brett-dev-eng-review-test-plan-20261210-224334.md`.

### Failure modes

| New path              | Realistic failure                                                                                  | Covered by                                                    | Seen by the user                   |
| --------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------- |
| help tree             | a near-echo help (an added error line) defeats the echo guard and spends budget on top-level names | budget cap; the 300-child fixture; evidence counts helps read | yes: the count in evidence         |
| help tree             | a slow machine times out helps another reads                                                       | timeout fixture; the not-answering count                      | yes: evidence names the count      |
| capability reader     | an opening phrase credits a flag that does not output JSON                                         | counter-table tests; the corpus render in U3                  | yes: evidence names the definition |
| spelling audit        | the spelling row shows the MUST's probe prose                                                      | E1's separate audit; G1                                       | no longer possible                 |
| spelling audit        | the top-level help does not run                                                                    | G3                                                            | yes: `skip` with today's wording   |
| validation at depth 2 | `a b --help --format json` runs the command                                                        | `--help` precedes the selector, as today at depth 1           | n/a: the probe prints help         |

No path is untested, unhandled, and silent: 0 critical gaps.

### Performance

- gh: 2.7 s today to about 7 s (estimated at the measured 64 ms per help); U4 measures it. Recorded by the DX review
  (X5).
- Runner cache memory: at most 256 depth-2 helps plus the depth-1 set, about 2 MB at gh's help size and about 6 MB at 20
  KB per help (estimated); the cache lives for one run.
- CI: the 300-child fixture spawns about 300 shell processes, about 1 to 3 s (estimated).
- No database or network path. No new finding.

### NOT in scope

- A runner-verb name list that never expands `run`, `exec`, or `x`: gh's `run` group is a real command group (R1).
- Changing `probe_help`'s partial-output rule for its existing callers: no requirement here asks for it.
- A combined spelling audit for all three capabilities: one audit per requirement matches the repo's one-file-per-audit
  shape.

### What already exists

- `subcommand_help::probe_subcommands` and `should_skip`: the depth-1 walk and skip list the tree extends.
- `help_probe::usage_tool_name`: the usage-line reader the usage-block reader sits beside.
- `flag_meaning::names_any`: the bounded-gap phrase matcher the reader calls.
- `output_flags` statics: the canonical names, referenced, not copied (C1).
- `BinaryRunner`'s cache: the reason a second audit over the same tree spawns nothing.

### Parallelization

| Step                 | Modules touched                                    | Depends on        |
| -------------------- | -------------------------------------------------- | ----------------- |
| U2 help tree         | `src/audits/behavioral/`, `src/runner/help_probe/` | none              |
| U3 capability reader | `src/audits/behavioral/`                           | none              |
| U4 P2 split          | `src/audits/behavioral/`, `src/principles/`, docs  | U1 merged, U2, U3 |
| U6, U8 (BC2)         | `src/audits/behavioral/`, `src/principles/`, docs  | U4, BC1 merged    |
| U9 (D)               | `src/principles/`, `.github/`                      | U4                |

- Lane A: U2 and U3 in parallel (disjoint files in one directory), then U4.
- Lane B: BC2 after A2. Lane C: D after A2, beside BC2.
- Conflict flag: BC2 and D both regenerate `docs/coverage-matrix.md` and `coverage/matrix.json`; the second to merge
  regenerates after rebase.
- Spec lane: A1, then BC1, in the spec repo.

### Completion summary

- Step 0: Scope Challenge — scope accepted as-is (smaller arrangement: B and C as BC1 and BC2)
- Reality rows: 7/7 applicable rows emitted, 2 unverified premises
- Architecture Review: 5 issues found
- Code Quality Review: 2 issues found
- Test Review: diagram produced, 5 gaps identified
- Performance Review: 0 issues found
- NOT in scope: written
- What already exists: written
- TODOS.md updates: 0 items proposed (no TODOS.md)
- Failure modes: 0 critical gaps flagged
- Unresolved decisions: 0 in this review
- Outside voice: codex, disabled (`codex_reviews` is disabled)
- Parallelization: 3 lanes, 2 parallel / 1 sequential
- Lake Score: N/A (no answer was scored for completeness; every choice is the reviewer's)

## Implementation Tasks

Synthesized from this review's findings; each lands inside the unit named.

- [ ] **T1 (P1, human: ~1h / CC: ~10min)** — U4 — Write each Row evidence wording and pin it with a fixture test
  - Surfaced by: X1, X3
  - Files: `src/audits/behavioral/json_output.rs`
  - Verify: the U4 test that holds each example verbatim
- [ ] **T2 (P1, human: ~30min / CC: ~5min)** — U4 — Rewrite README § The settings' `json_probe` paragraph and the
  self-audit sample count
  - Surfaced by: X2
  - Files: `README.md`
  - Verify: `rg -n 'is not the alias' README.md` prints nothing
- [ ] **T3 (P2, human: ~1h / CC: ~10min)** — U2 — Count helps that did not answer and name the count in evidence
  - Surfaced by: X6
  - Files: `src/audits/behavioral/subcommand_help.rs`, `src/audits/behavioral/json_output.rs`
  - Verify: U2's timeout fixture test
- [ ] **T4 (P2, human: ~30min / CC: ~5min)** — U4 — Time gh and the slow-help tools; changelog line on exit 1
  - Surfaced by: X4, X5
  - Files: the anc PR body
  - Verify: `gtime -f '%e s %M KB' anc audit --command sqlite-utils` before and after

From the eng review:

- [ ] **T5 (P1, human: ~3h / CC: ~15min)** — U4 — Build the P2 spelling row as its own audit over the shared tree
  - Surfaced by: E1
  - Files: `src/audits/behavioral/output_flag_spelling.rs`, `src/audits/behavioral/mod.rs`
  - Verify: the U4 test with `json_probe` and `--report-format` (spelling `warn`, no probe prose)
- [ ] **T6 (P1, human: ~3h / CC: ~15min)** — U2 — Replace P2's subcommand loop with the tree, `Ok` only, usage-block
  placeholder guard
  - Surfaced by: E2, E4
  - Files: `src/audits/behavioral/subcommand_help.rs`, `src/runner/help_probe/mod.rs`,
    `src/audits/behavioral/json_output.rs`
  - Verify: the U2 test that P2 reads the same helps as today's loop, and the `<command>`-in-description test
- [ ] **T7 (P2, human: ~1h / CC: ~10min)** — U3 — Put the reader in `capability.rs`, referencing the `output_flags`
  statics
  - Surfaced by: C1, C2
  - Files: `src/audits/behavioral/capability.rs`, `src/audits/behavioral/output_flags.rs`
  - Verify: the `--output <FILE>` test
- [ ] **T8 (P2, human: ~2h / CC: ~10min)** — U4 — Add the `json_probe`, suppression, and help-failure tests; name the
  four P2 tests that change
  - Surfaced by: G1, G2, G3, G4
  - Files: `src/audits/behavioral/json_output.rs`, `src/audits/behavioral/output_flag_spelling.rs`
  - Verify: each new test observed failing before its change, quoted in the PR
- [ ] **T9 (P3, human: ~10min / CC: ~2min)** — U10 — Name the site's order (spec, matrix, scorecards) in the hand-off
  - Surfaced by: E5
  - Files: the `SendMessage` to agentnative-site-prime
  - Verify: the hand-off message lists the order

## Review log

- 2026-12-10: plan written (`status: proposed`).
- 2026-12-10: `/plan-devex-review` started (Opus 5.5).
- 2026-12-10: `/plan-devex-review` ended (Opus 5.5, DX POLISH): overall 6 → 8. Added Row evidence (each new status's
  wording, with a `json_probe` pointer on every P2 `skip`), U4's README rewrite of the `json_probe` paragraph, the
  exit-1 changelog line, U2's count of helps that do not answer, and the worst-case audit time. Outside voice disabled.
- 2026-12-10: `/plan-eng-review` started (Opus 5.5).
- 2026-12-10: `/plan-eng-review` ended (Opus 5.5, FULL_REVIEW): 12 issues, 0 critical gaps, all applied. Spelling rows
  become their own audits, because a covered row's evidence cannot differ from the MUST's; the help tree replaces P2's
  own loop and keeps its `Ok`-only rule; the placeholder guard reads the usage line; R7 names the validation probes; the
  reader moves to a new `capability.rs` and references the `output_flags` statics; groups B and C ship as one spec PR
  and one anc PR (5 PRs); five test gaps filled; the Verification Contract's `cargo test` call fixed. Outside voice
  disabled.
- 2026-12-10: `/compound-engineering:ce-doc-review` started (Opus 5.5, non-interactive).
- 2026-12-10: `/compound-engineering:ce-doc-review` ended (Opus 5.5, non-interactive, full: coherence, feasibility,
  scope-guardian, product-lens, adversarial; cross-model pass not run because this machine's `CROSS_MODEL_PEERS` is
  `none`). 19 findings, 17 after merging duplicates, 16 applied: the MUST looks for a canonical name first so no passing
  row moves down; the placeholder guard reads the whole usage block, so gh's bare `USAGE` and cobra's two-line usage
  expand; the walk is lazy and the self-audit reads no depth-2 help; D1 states that a spelling `warn` is a net loss
  where the MUST already counted a canonical name (git-cliff, sqlite-utils); D3 covers no-pager's depth too and blocks
  U5 and U7; U9 delivers all of U20; no-pager's anywhere-match is a stated exception in `flag-names.md`; U1's
  applicability uses the prose `{if: …}` form and leaves `CHANGELOG.md` to the release; the `--quiet` edit to
  `p6-may-standard-names` is dropped. Not applied: adding the eight registry tools at 69 and 70 to the pre-release
  sample (U10 checks them at rescore).
- 2026-12-11: D1 to D4 decided by agentnative-cli-prime from the evidence in Open Questions: per-MUST SHOULD spelling
  rows, all three groups split, quiet and no-pager at the top level, spec 0.9.0 with `schema_version` `0.10`.
- 2026-12-12: A2 split (Brett): U2 ships alone as A2a within today's spec text; U3 and U4 stay parked as A2b. Spec
  work, A1 included, is stopped while the spec repo folds into agentnative-site.
- 2026-12-12: A2a #362 (U2) round 1 started (Opus) at 93de4e6: `/compound-engineering:ce-code-review` and
  `/devex-review`. Measured on 93de4e6 merged with dev: gh 2.106.1 69 to 71 (`p2-must-output-flag` opt_out to skip;
  `p2-must-schema-print` n_a to skip), no other tool in the sample moves, gh probe calls 43 to 101, gh median 2.07 s to
  5.27 s.
- 2026-12-12: A2a #362 `/devex-review` round 1 ended (Opus) at 93de4e6: 0 P0/P1. gh crossing the badge floor is now
  disclosed in the body and changelog; one evidence nit fixed in 50b62b4 (its assertion failed first). Three findings
  became Risks rows: the untimed walk over hung helps, `high` confidence on an `opt_out` from an incomplete walk (A2b
  sets `medium`), and `p2-may-more-formats` reading only the top-level help (A2b moves it onto the help tree).
- 2026-12-12: A2a #362 `/compound-engineering:ce-code-review` round 1 ended (Opus, 21.8 min) at 93de4e6: ready with
  fixes, one P1 and four P3. P1: validating a depth-2 path with `--version` ran a hand-rolled leaf that shifts past
  unknown options (reproduced twice: `project close --version --format json` logged an irreversible action and P2 scored
  `pass` from its JSON); depth-2 validation now runs `--help` only, R7 says so, and a round 2 checks that fix alone.
  P3s: the "within 5 s" ending was wrong for crashes and spawn failures, so the evidence row now ends "did not answer
  and were not read"; stale test names for the deleted loop and "below them" after one subcommand are fixed; the two
  usage-block readers' disagreement on gh's `USAGE` is a Risks row. Residual risks became Risks rows (dev's depth-1
  `--version` form, `--help` probes at leaves), and A2b moves the tree into `help_tree.rs`.
- 2026-12-12: A2a #362 `/compound-engineering:ce-code-review` round 2 started (Opus) at 7865ec8, base 93de4e6: the P1
  fix (a two-command path validates with `--help` only; gh still scores 71 with `skip`, at 99 calls) and the
  plan-directed evidence ending, with the P3 fixes checked for regressions only.
- 2026-12-12: A2a #362 `/compound-engineering:ce-code-review` round 2 ended (Opus) at 7865ec8: ready to merge; the P1 is
  closed, with the new test failing (`left: Pass`) when the guard is removed, and no regression in the P3 fixes. Left as
  is: when the walk is cut and every help below the groups fails, the evidence drops the "first 256 of N" wording while
  the unanswered count still reads 256. #362 is out of draft with CI green.

## GSTACK REVIEW REPORT

| Review         | Trigger                                               | Why                             | Runs | Status      | Findings                                      |
| -------------- | ----------------------------------------------------- | ------------------------------- | ---- | ----------- | --------------------------------------------- |
| CEO Review     | `/plan-ceo-review`                                    | Scope & strategy                | 0    | —           | —                                             |
| Outside Review | codex via `/plan-devex-review` and `/plan-eng-review` | Independent 2nd opinion         | 2    | disabled    | skipped: `codex_reviews` is disabled          |
| Eng Review     | `/plan-eng-review`                                    | Architecture & tests (required) | 1    | ISSUES OPEN | 12 issues, 0 critical gaps                    |
| Design Review  | `/plan-design-review`                                 | UI/UX gaps                      | 0    | —           | —                                             |
| DX Review      | `/plan-devex-review`                                  | Developer experience gaps       | 1    | CLEAR       | score: 6/10 → 8/10, TTHW: never → under 2 min |

- **OUTSIDE COVERAGE:** codex, plan-review phase, disabled by configuration for both reviews; no outside reviewer ran.
- **VERDICT:** DX CLEARED. Eng Review logs ISSUES OPEN because it found 12 issues; each is applied in this plan, none is
  unresolved, and no critical gap remains. Eng review required by the report rule until a clean run.

**UNRESOLVED DECISIONS:** none; D1 to D4 are decided (Open Questions).
