# Changelog

All notable changes to this repository are documented here: governance, validator, release infrastructure, README, decision records.

Changes to the standard itself (principle MUST/SHOULD/MAY tier moves, requirement IDs added/removed/renamed, applicability shifts) are tracked per-principle in `principles/p*-*.md` via the `last-revised:` calver frontmatter field and the `## Pressure test notes` section appended to each file.

## [0.8.0] - 2026-12-08

### Added

- Add to `p5-must-force-yes` an author's declaration: a tool's author can declare that a subcommand whose name reads as destructive does not have the destructive effect, and a grader that detects destructive operations by name applies the declaration as the author's claim. A declaration cannot cover a subcommand named `delete`, `destroy`, `purge`, or `wipe`, which requires the confirmation flag whatever its author declares. by @brettdavies in [#75](https://github.com/brettdavies/agentnative/pull/75)

### Changed

- Change the PR template to open with Summary, Changelog, Type of Change, Related Issues/Stories, Testing, and Files Modified, ahead of the Linked audit review, Human reviewer, and AI disclosure sections; the Changelog subsections are Breaking changes, Added, Changed, Deprecated, Removed, Fixed, and Documentation. by @brettdavies in [#74](https://github.com/brettdavies/agentnative/pull/74)
- Change `p5-must-force-yes` to define a destructive operation by its effect: it deletes or overwrites data the tool cannot regenerate, or modifies many records at once. Clearing data the tool rebuilds on demand, such as a cache, is not destructive. by @brettdavies in [#75](https://github.com/brettdavies/agentnative/pull/75)
- Change `p2-must-output-flag` to accept an output-format option under another name, such as `--format` or `--output-format`, when its definition in `--help` names `json`; `--output` stays canonical. by @brettdavies in [#77](https://github.com/brettdavies/agentnative/pull/77)
- Change `p2-must-json-errors` and `p4-should-json-error-output` to apply under any active JSON output mode, which P2 defines as `--output json`, a `--json` or `--jsonl` alias, or such an option, on the top-level command or a subcommand.
- Change the single-letter reading rule: a single letter meets a requirement only when the help line whose leading names declare it states the requirement's meaning, through a long name the requirement accepts on that line or a description that names the meaning. A requirement that names a letter does not credit it by name, so `-v  Increase verbosity` meets `p7-should-verbose` and not `p3-should-version-short`, and `-v, --version` meets `p3-should-version-short` and not `p7-should-verbose`. by @brettdavies in [#78](https://github.com/brettdavies/agentnative/pull/78)
- Move the flag-name reading rule from the README to `principles/flag-names.md`, which consumers vendor beside `principles/scoring.md`.
- Change `p2-must-json-errors` to define its three fields by role (an error class, a machine-matchable code, a human message) and name `{error, kind, message}` and `{status, reason, exit_code, message}` as conforming spellings. by @brettdavies in [#79](https://github.com/brettdavies/agentnative/pull/79)
- Change `p3-should-unprefixed-command-list` so the bare invocation line MAY add argument placeholders written as `[x]`, `<x>`, or an all-caps metavariable. An entry with a command word is not that line. by @brettdavies in [#81](https://github.com/brettdavies/agentnative/pull/81)
- Change `p7-should-limit` to accept an option whose definition bounds the number of items returned, with `--limit` canonical and `--max`, `--top`, and `-n` named as examples that each count by their definition. by @brettdavies in [#82](https://github.com/brettdavies/agentnative/pull/82)
- Change `p7-should-timeout` to apply to commands that can run unbounded (a subcommand named for serving, watching, tailing, following, or streaming, or a tool whose own help describes it as a server or watcher) rather than every CLI, and name `--deadline` and `--max-time` as documented equivalents of `--timeout`.
- Change `p6-must-timeout-network` to name `--deadline` and `--max-time` as documented equivalents of `--timeout`.
- Change `p7-may-cursor-pagination` to name `--cursor` beside `--after` and `--before`, and state that positional paging (`--page`, `--offset`) does not meet it.
- Change `p1-should-tty-detection` to name stdin as the detection stream, plus stderr where a prompt renders there, in its summary, prose, and examples. A check on stdout alone does not count. by @brettdavies in [#83](https://github.com/brettdavies/agentnative/pull/83)
- Change `p1-must-no-browser` to apply to CLIs that authenticate through a browser-based flow. A tool whose only credentials are static has no browser to avoid, and `p1-must-secret-non-leaky-path` governs how it reads them. by @brettdavies in [#84](https://github.com/brettdavies/agentnative/pull/84)
- Change `p1-must-no-interactive` to name `--non-interactive`, `--batch`, `--yes`, `--no-input`, `--print`, and `--assume-yes` as accepted spellings of `--no-interactive`. by @brettdavies in [#85](https://github.com/brettdavies/agentnative/pull/85)
- Change `p1-may-rich-tui` to name `--tui`, `--interactive`, and `--ui` as the flags that select a rich interactive experience.

### Fixed

- Fix the 0.6.0 changelog entry for #48, which the v0.7.0 release split across two lines, and keep PR bodies with CRLF line endings from splitting a generated changelog bullet. by @brettdavies in [#72](https://github.com/brettdavies/agentnative/pull/72)
- Fix `scripts/hooks/pre-push` failing every `release/*` and `main` push at the pack-README drift stage: the stage now skips with a warning when no pack file under `styles/` is tracked, as the prose-check stage does. by @brettdavies in [#90](https://github.com/brettdavies/agentnative/pull/90)

**Full Changelog**: [v0.7.0...v0.8.0](https://github.com/brettdavies/agentnative/compare/v0.7.0...v0.8.0)

## [0.7.0] - 2026-10-28

### Added

- Add a reading rule for flag names in requirement text: a requirement names a flag by its double-dash spelling, a tool whose help declares no double-dash name meets it with the single-dash spelling, and a single letter meets only a requirement that names that letter. by @brettdavies in [#59](https://github.com/brettdavies/agentnative/pull/59)

### Changed

- Change P3 `p3-must-subcommand-examples` to apply to subcommands that take their own arguments or options; a subcommand that takes none (no positional argument, no nested commands, no option beyond help and the global flags) is exempt. by @brettdavies in [#58](https://github.com/brettdavies/agentnative/pull/58)
- Change P5 `p5-must-force-yes` to accept a confirmation flag under another name when the command's `--help` documents it as confirming without a prompt, with `--yes` and `--force` as the recommended names.
- Change P2 `p2-must-schema-print` to accept a documented introspection command under another name as the schema surface, with `schema` / `--schema` as the recommended surface.

### Fixed

- Fix the generated changelog section to stamp its date in UTC, so a release's date does not depend on the operator's time zone. by @brettdavies in [#57](https://github.com/brettdavies/agentnative/pull/57)
- Fix the audit IDs each principle lists as measuring it, which named seven IDs `anc` does not report and omitted others. by @brettdavies in [#58](https://github.com/brettdavies/agentnative/pull/58)
- Fix the `last-revised` check to use the UTC calendar date, so a date stamped in any time zone matches the one CI expects. by @brettdavies in [#64](https://github.com/brettdavies/agentnative/pull/64)

**Full Changelog**: [v0.6.0...v0.7.0](https://github.com/brettdavies/agentnative/compare/v0.6.0...v0.7.0)

## [0.6.0] - 2026-10-05

### Added

- Add `p3-should-unprefixed-command-list` (SHOULD, applies when the CLI uses subcommands): command-list entries name the command directly rather than repeating the binary name as a prefix. by @brettdavies in [#53](https://github.com/brettdavies/agentnative/pull/53)

### Changed

- Vale rule packs (`styles/brand/`, `styles/spec/`), `.vale.ini`, and `scripts/prose-check.sh` are now dev-only contributor tooling. `BRAND.md` and `PRODUCT.md` are named as the authoritative voice contract in their place; the packs enforce on contributor PRs against `dev` and do not ship to `main`. by @brettdavies in [#45](https://github.com/brettdavies/agentnative/pull/45)
- `scripts/hooks/pre-push` gracefully skips the prose-check stage with a warning when the stack is absent (normal on `main`), instead of failing.
- `.github/workflows/guard-main-docs.yml` passes `styles/,.vale.ini,scripts/prose-check.sh` as `extra_paths` to the reusable `brettdavies/.github` guard-main-docs workflow (`@main`, after `brettdavies/.github` PR #31 released the input). The prose-check stack is now blocked from `main` PRs by the global guard rather than a local inline job.
- `RELEASES.md` documents the dev-direct commit exception covering engineering docs (`docs/architecture/`, `docs/plans/`, etc.) and the prose-check stack.
- `scripts/generate-changelog.py` (consolidated Python) replaces `scripts/generate-changelog.sh`. Same flags (`[--tag vX.Y.Z]`, `--check`, `--dry-run`), same git-cliff + PR-body pipeline, plus duplicate-section guard. by @brettdavies in [#48](https://github.com/brettdavies/agentnative/pull/48)

### Documentation

- Release docs and `cliff.toml` / `publish.yml` comments name `generate-changelog.py` as the entry point. by @brettdavies in [#48](https://github.com/brettdavies/agentnative/pull/48)

**Full Changelog**: [v0.5.0...v0.6.0](https://github.com/brettdavies/agentnative/compare/v0.5.0...v0.6.0)

## [0.5.0] - 2026-05-30

### Added

- Three-tier contribution framework (Signal / Proposal / Code) in `CONTRIBUTING.md` with a "Where to file what" routing table covering all four repos by @brettdavies in [#30](https://github.com/brettdavies/agentnative/pull/30)
- `00-blank.yml` issue template, sort-prefixed to the top of the picker, with an agent-facing footer redirecting to structured templates
- Fourth `contact_link` in `.github/ISSUE_TEMPLATE/config.yml` routing skill-bundle issues to the bundle repo
- `p3-must-version` (universal MUST): top-level `--version` prints a non-empty version line and exits 0. by @brettdavies in [#33](https://github.com/brettdavies/agentnative/pull/33)
- `p3-should-version-short` (universal SHOULD): a short alias (`-V` per clap default; `-v` per Node/npm/Bun/Yarn/Make convention; `-version` per Go's `flag` package) accompanies `--version`. Any of the three forms is sufficient.
- Conditional applicability shape `{kind: conditional, antecedent: {check_id: <id>}}` for machine-checkable conditionals. The `check_id` is a verifier identifier, not a requirement `id`; the v1 schema is single-antecedent only, with compound antecedents (`op`/`checks`) deferred to v2 and rejected by the validator. by @brettdavies in [#34](https://github.com/brettdavies/agentnative/pull/34)
- Antecedent-status propagation table mapping the antecedent's status (under the 7-status taxonomy: `pass`, `warn`, `fail`, `opt_out`, `n_a`, `skip`, `error`) to the consequent's emission, including the inheritance rules for `skip` and `error`.
- Add `principles/scoring.md` defining the leaderboard scoring formula: a binary-behavior, credit-weighted ratio with `opt_out` counted and `n_a`/`skip`/`error` excluded, plus four badge cohort bands. by @brettdavies in [#39](https://github.com/brettdavies/agentnative/pull/39)

### Changed

- Issue template `grade-a-cli.yml` renamed to `grading-finding.yml`, with `name`, `description`, and `labels` updated to match the actual purpose by @brettdavies in [#30](https://github.com/brettdavies/agentnative/pull/30)
- `RELEASES.md` reduced from runbook-plus-rationale (339 lines) to runbook-only (201 lines), cross-linking the new rationale doc
- `AGENTS.md` updated from three-repo to four-repo ecosystem; template references updated
- `scripts/prose-check.sh` default `LANGUAGETOOL_URL` is now `http://languagetool:8081` (service-name default; consumers override via env var)
- Migrate p2 (`p2-must-schema-print`, `p2-should-schema-file`) and p8 (`p8-must-bundle-install`, `p8-may-install-all`, `p8-may-bundle-update`) applicability from `{if: <reason>}` to the new shape. Antecedent for p2 is `p2-json-output`; for p8 is `p8-bundle-exists`. No tier changes. by @brettdavies in [#34](https://github.com/brettdavies/agentnative/pull/34)
- `last-revised` discipline tightened: any frontmatter mutation (summary rewrites, applicability shape migrations, tier changes, requirement add/remove, status flips, reordering) stamps today's date. Prose-only edits below the closing `---` fence remain exempt. Enforced by `scripts/check-last-revised.mjs` at pre-push and PR CI. by @brettdavies in [#38](https://github.com/brettdavies/agentnative/pull/38)
- Lower the badge eligibility floor from 80% to 70%. by @brettdavies in [#39](https://github.com/brettdavies/agentnative/pull/39)
- Replace the badge's three-color threshold with four cohort bands (Exemplary >= 85, Strong 80-84, Solid 75-79, Qualified 70-74).
- Rename the conditional-antecedent frontmatter field `check_id` to `audit_id`. This is a breaking change to the principle-frontmatter shape: consumers that parse `applicability.antecedent` read `audit_id` instead of `check_id`. by @brettdavies in [#40](https://github.com/brettdavies/agentnative/pull/40)
- Rename the standard's conformance vocabulary from `check` to `audit` (the `anc audit` subcommand, "audit IDs", "auditor") across principle prose and governance docs.

### Fixed

- Backfilled `last-revised` on p1, p2, p4, p5, p6, p7, p8 to match each file's most recent substantive frontmatter change. p3 was already correct. by @brettdavies in [#38](https://github.com/brettdavies/agentnative/pull/38)
- The `last-revised` discipline check runs only on PRs targeting `dev`, so release PRs to `main` no longer fail it for principles revised on an earlier day. by @brettdavies in [#41](https://github.com/brettdavies/agentnative/pull/41)

### Removed

- `docs/architecture/languagetool-deployment.md` (deployment knowledge compounded into the shared `solutions-docs` repo as `self-hosted-languagetool-for-prose-check-stacks-2026-05-20.md`) by @brettdavies in [#30](https://github.com/brettdavies/agentnative/pull/30)

**Full Changelog**: [v0.4.0...v0.5.0](https://github.com/brettdavies/agentnative/compare/v0.4.0...v0.5.0)

## [0.4.0] - 2026-05-07

### Added

- P1 MUST `p1-must-secret-non-leaky-path` (conditional on CLI accepting secret material): sensitive inputs are readable via stdin or a `--*-file` flag; flag-value and env-var inputs MAY exist for convenience but MUST NOT be the only path. by @brettdavies in [#25](https://github.com/brettdavies/agentnative/pull/25)
- P2 MUST `p2-must-schema-print` (conditional on structured output): expose the output schema via a `schema` subcommand or `--schema` flag, runtime-discoverable, with a documented format identifier (canonical recommendation: JSON Schema 2020-12).
- P2 SHOULD `p2-should-schema-file` (conditional on structured output): also export the schema to a stable file path so CI and static-analysis consumers can pin without invoking the tool.
- P2 SHOULD `p2-should-json-aliases`: accept `--json` and `--jsonl` as aliases for `--output json` and `--output jsonl`.
- P4 SHOULD `p4-should-enumerate-valid-set` (conditional on closed-set rejection): when rejecting input against an enum or fixed-allowed-values set, the error message includes the valid set.
- P6 MUST `p6-must-sigterm` (conditional on long-running operations): flush or roll back partial writes, release locks, exit non-zero within a bounded shutdown window. Next invocation succeeds without manual cleanup.
- P6 MAY `p6-may-standard-names` (conditional on subcommands): follow community-standard verbs (`get` / `list` / `create` / `update` / `delete`) and flag spellings (`--force`, `--yes`, `--limit`, `--quiet`, `--verbose`).
- New principle **P8 Discoverable Through Agent Skill Bundles** (four requirements: `p8-must-bundle-install`, `p8-should-bundle-exists`, `p8-may-install-all`, `p8-may-bundle-update`). CLIs ship a top-level skill bundle (`AGENTS.md`, `SKILL.md`, or equivalent) and provide an install path that registers the bundle with installed agent runtimes (canonical form: `tool skill install [<host>]`).

### Changed

- `VERSION`: 0.3.1 → 0.4.0 (MINOR per `principles/AGENTS.md`'s versioning rules; new MUSTs added). by @brettdavies in [#25](https://github.com/brettdavies/agentnative/pull/25)
- `.impeccable.md`: new spec-channel anti-pattern "No false canonicalization". When a bullet names an outcome the implementer can satisfy any way, prose uses indefinite articles and avoids language that canonicalizes one shape; when a bullet names a citable single-shape pattern, prose uses definite articles and cites the source.

**Full Changelog**: [v0.3.1...v0.4.0](https://github.com/brettdavies/agentnative/compare/v0.3.1...v0.4.0)

## [0.3.1] - 2026-05-07

### Added

- Badge claim convention (`docs/badge.md`) defines eligibility floor (≥80% pass-rate), embed shape, score-text format, color thresholds, and version-pinning posture for tool authors who self-host the agent-native badge linked to a live scorecard. by @brettdavies in [#20](https://github.com/brettdavies/agentnative/pull/20)
- README and CONTRIBUTING pointers to the badge convention so HN visitors and tool authors land on the convention from the two top-level entry points.
- Add `BRAND.md` at the repo root. Universal voice and identity SoT shared across the spec, site, linter, and skill bundle channels. Each channel inherits the shared identity and adds register and artifacts in its own `.impeccable.md`. by @brettdavies in [#22](https://github.com/brettdavies/agentnative/pull/22)
- Add spec-channel `.impeccable.md`: RFC 2119 register rules, third-person standards voice, no-implementation-leakage anti-patterns. Narrative identity layer; literal phrase enforcement lives in the `spec` Vale rule pack.
- Add `## Acknowledgements` to README. Names foundational CLI doctrine (12-factor, POSIX, clig.dev, NO_COLOR, XDG), parallel agent-CLI synthesis sources, the spec's proximate ancestors, and the anc.dev ecosystem's mechanism contribution.
- Add deterministic pre-push voice enforcement: Vale rule packs (`styles/brand/`, `styles/spec/`), LanguageTool grammar checks over the Tailnet (graceful skip when unreachable), and pack-README drift detection. One-time setup per contributor: `brew install vale jaq bun && vale sync` after activating `core.hooksPath scripts/hooks`. The layered SoT, orchestrator behavior, contributor flow, and deferred follow-ups live in the `dev`-only architecture docs.

### Changed

- Rename README "trifecta" to "four artifacts"; add `agentnative-skill` as a first-class artifact alongside the spec, the linter, and the leaderboard. by @brettdavies in [#22](https://github.com/brettdavies/agentnative/pull/22)
- Drop `docs/architecture/voice-enforcement.md` references from main-shipped files (`AGENTS.md`, `CONTRIBUTING.md`, `principles/AGENTS.md`, `.gitignore` comment). Replace the pointers with inline narrative that names the rule packs and the LT graceful-skip behavior. The architecture docs stay on `dev` as contributor-side reference and are not shipped to `main`. by @brettdavies in [#24](https://github.com/brettdavies/agentnative/pull/24)
- Update the `RELEASES.md` Prose scrubbing procedure to scrub-before-submit. Step 1 covers three entry points (scratch authoring for `gh pr create`, fetch-then-clean for `gh pr edit`, `cp CHANGELOG.md` for changelog scrub); step 6 submits the cleaned version once via `--body-file`.

**Full Changelog**: [v0.3.0...v0.3.1](https://github.com/brettdavies/agentnative/compare/v0.3.0...v0.3.1)

## [0.3.0] - 2026-04-28

### Added

- `active` status value for principles, joining `draft | under-review | locked` as the default state for shipped principles. by @brettdavies in [#12](https://github.com/brettdavies/agentnative/pull/12)
- README `## Status` section and HN-scroller hook explaining the active-with-pressure-tests-welcome posture.

### Changed

- All 7 principles flipped from `status: draft` to `status: active` for the v0.3.0 release. by @brettdavies in [#12](https://github.com/brettdavies/agentnative/pull/12)
- `principles/AGENTS.md` pressure-test protocol updated for the new status lifecycle (`active` is the default; `under-review` is reserved for substantive critique cycles).
- README restructured for HN-visitor flow: new `## The trifecta` callout (spec + linter + leaderboard as equals); `## Quick start` lead with `brew install brettdavies/tap/agentnative`; `## Live leaderboard` preview table; admin sections (Versioning, Decision records, Related, Contributing, License) reordered below spec content. License section tightened from 4 paragraphs to 3 bullets; Contributing tightened from 4-bullet list to 1 paragraph. by @brettdavies in [#14](https://github.com/brettdavies/agentnative/pull/14)
- README leaderboard URLs corrected from bare `anc.dev` to `anc.dev/scorecards`.
- AGENTS.md adds `brettdavies/agentnative-skill` as a documented downstream consumer (introductory list + cross-repo context table); replaces the prior `~/.claude/skills/agent-native-cli/` row with the public `~/dev/agentnative-skill` row.

### Documentation

- G11 red-team pass on all 7 principle files via `compound-engineering:ce-adversarial-document-reviewer`. 25 findings: 11 prose edits applied (P1 TUI parenthetical, P2 sysexits acknowledgment, P4 dependency-gating cleanup, P5 `--dry-run` write-gate + retry hedge, P6 SIGPIPE language-neutral + global-flags behavioral lead, P7 LLM-vs-non-LLM cost generalization), 10 `[later]` notes appended for v0.4.0 follow-up, 2 `[wontfix]` notes, 2 skipped. No requirement IDs added/removed/renamed; no level/applicability changes; no `last-revised:` bumps; no VERSION bump triggered. by @brettdavies in [#13](https://github.com/brettdavies/agentnative/pull/13)
- Three summary-text tightenings (P4 `gating-before-network`, P6 `sigpipe`, P6 `global-flags`) introduce mild registry-readable drift documented in pressure-test notes for v0.4.0 follow-up.

**Full Changelog**: [v0.2.0...v0.3.0](https://github.com/brettdavies/agentnative/compare/v0.2.0...v0.3.0)

## [0.2.0] - 2026-04-23

### Added

- Per-principle `requirements[]` frontmatter contract: 46 stable requirement IDs (`p1-must-env-var` … `p7-may-auto-verbosity`) with `level`, `applicability`, and `summary`. by @brettdavies in [#3](https://github.com/brettdavies/agentnative/pull/3)
- `status: draft | under-review | locked` field on every principle.
- `principles/AGENTS.md` authoring conventions and pressure-test protocol.
- `docs/decisions/` named records: P1 behavioral-MUST doctrine, naming rationale.
- `scripts/generate-changelog.sh` — two-stage release-note generator that runs `git-cliff` for the skeleton and a Python post-processor to fetch PR bodies from the GitHub API and expand each entry with `### Added / Changed / Fixed / Removed / Security` subsections. Ported from `brettdavies/agentnative`. by @brettdavies in [#9](https://github.com/brettdavies/agentnative/pull/9)

### Changed

- Requirement IDs are now sourced from this repo; `agentnative-cli` will vendor the spec and drift-check against it (previously the CLI embedded the list in `src/principles/registry.rs`). by @brettdavies in [#3](https://github.com/brettdavies/agentnative/pull/3)
- `CONTRIBUTING.md`: versioning rule now covers frontmatter-shape changes as MINOR.
- `cliff.toml` switched from fragile commit-body-header parsing (which broke when markdown headers got stripped during cherry-picks) to subject-line-with-PR-link rendering. The PR body is now the source of truth for release notes. by @brettdavies in [#9](https://github.com/brettdavies/agentnative/pull/9)

**Full Changelog**: [v0.1.1...v0.2.0](https://github.com/brettdavies/agentnative/compare/v0.1.1...v0.2.0)

## [0.1.1] - 2026-04-20

### Added

- Seven agent-native principles (P1–P7) published with `last-revised: 2026-04-20` per-principle calver.
- Governance model: three-repo architecture (spec / CLI / site), AI disclosure on all contributions, human co-sign on
  principle edits and PRs, coupled-release protocol between spec and checker.

### Changed

- P1 "Non-Interactive by Default" — applicability gates added (help-on-bare-invocation, agentic flag,
  stdin-as-primary-input).
