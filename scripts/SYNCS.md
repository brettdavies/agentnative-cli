# Cross-repo sync map

How spec / skill / coverage data flows in and out of this repo. Source of truth for sync mechanisms. Update when scripts
or workflows change.

This file complements the per-script header comments (which document mechanism + env vars) and the prose in
`RELEASES.md` / `CLAUDE.md` / `AGENTS.md` (which document a single sync point in context). The job here is to lay every
sync edge out in one table so the system is legible at a glance.

## Cross-repo data map

```mermaid
flowchart LR
    subgraph Inbound["Inbound — data INTO this repo"]
        SPEC["agentnative-site<br/>src/data/spec/<br/>(principles + VERSION + CHANGELOG)"]
        SITE_IN["agentnative-site<br/>src/data/skill/skill.json"]
        SITE_WEB["agentnative-site<br/>web-audit registry, shared constants,<br/>conformance corpus"]
        MAIN["self: main branch<br/>(Cargo.toml, Cargo.lock, CHANGELOG,<br/>release-prep edits)"]
    end

    CLI(["agentnative-cli<br/>(this repo)"])

    subgraph Outbound["Outbound — data OUT of this repo"]
        SITE_COV["agentnative-site<br/>coverage-matrix.json"]
        SITE_SCORE["agentnative-site<br/>per-tool scorecards"]
        TAP["brettdavies/homebrew-tap<br/>(formula)"]
        CRATES["crates.io<br/>(agentnative crate)"]
    end

    SPEC -->|"sync-spec.sh (gh api, latest release tag or --ref)"| CLI
    SITE_IN -->|sync-skill-fixture.sh| CLI
    SITE_WEB -->|web-audit-bump.yml<br/>sync-web-audit.sh| CLI
    MAIN -->|sync-dev-after-release.sh<br/>main → dev| CLI

    CLI -->|site's sync-coverage-matrix.sh<br/>(cli is authoritative)| SITE_COV
    CLI -->|site's regen-scorecards.sh<br/>(anc audit ... --output json)| SITE_SCORE
    CLI -->|release.yml<br/>repository_dispatch:update-formula| TAP
    CLI -->|release.yml<br/>cargo publish via OIDC| CRATES

    TAP -.->|repository_dispatch:finalize-release<br/>(inverse — flips make_latest)| CLI

    classDef repo fill:#1f2937,stroke:#60a5fa,color:#f9fafb
    classDef self fill:#0f766e,stroke:#5eead4,color:#f0fdfa
    class SPEC,SITE_IN,SITE_WEB,MAIN,SITE_COV,SITE_SCORE,TAP,CRATES repo
    class CLI self
```

## Upstream: data flowing INTO this repo

| Source                                                                                                             | Mechanism                                                                                                                                                                                                                                      | What's synced                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Trigger / cadence                                                                                                                                                                                                                                                                                                                                                             | Drift check                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `brettdavies/agentnative-site` `src/data/spec/`; default the latest release tag, or any branch/tag/SHA via `--ref` | `scripts/sync-spec.sh` (manual; `gh api`-based, stages every file before writing any, falls back to a site checkout at `$SPEC_ROOT` on a transport or auth failure; `--ref <branch\|tag\|SHA>` or `SPEC_REF` env var vendors any explicit ref) | `src/data/spec/principles/p*-*.md` + `principles/scoring.md` + `principles/flag-names.md` + `src/data/spec/VERSION` + `CHANGELOG.md` → `src/principles/spec/`                                                                                                                                                                                                                                                                                                                                                                                                | The spec is frozen at 0.8.0. The release checklist (`RELEASES-PREFLIGHT.md`) runs the sync with no arguments and expects no diff; rerun after a site release that changes `src/data/spec/`. `--ref dev` (or a SHA) reads site work that no release carries yet; the script prints the resolved short SHA for the consumer PR body.                                            | `build.rs` is *intentionally loud*: it fails on missing `VERSION`, missing `principles/` dir, parse errors, duplicate IDs, or missing fields. `cargo test` (`integration::*` + `dangling_cover_ids`) catches `covers()` IDs that drift from the vendored registry.                                                                                                                                                                                                                                                                                                                                                                                                                |
| `brettdavies/agentnative-site` `src/data/skill/skill.json` @ `dev`                                                 | `scripts/sync-skill-fixture.sh` (manual; `--check` in CI)                                                                                                                                                                                      | Skill bundle manifest (install map / hosts) → `src/skill_install/skill.json`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Rerun whenever the site changes `src/data/skill/skill.json`. Step 3 of `RELEASES.md` § Version carriers captures this for every release.                                                                                                                                                                                                                                      | `.github/workflows/skill-fixture-drift.yml` runs `sync-skill-fixture.sh --check` on every PR + push to main/dev. Within a build, the fixture and the Rust codegen map cannot drift relative to each other: both are single-sourced from the committed JSON.                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `brettdavies/agentnative-site` web-audit inputs @ `dev`                                                            | `.github/workflows/web-audit-bump.yml` runs `scripts/web-audit-bump.sh`, which pins with `scripts/sync-web-audit.sh`                                                                                                                           | `src/data/web-audit/contract/build/` → `src/web_audit/vendored/contract/` and `src/data/web-audit/contract/test/` → `tests/fixtures/web-audit-contract/`, each whole, with the pin in `src/web_audit/vendored/SITE_SHA`                                                                                                                                                                                                                                                                                                                                      | On every push to `dev` and daily once a release carries the workflow to `main`, or `gh workflow run web-audit-bump.yml --ref dev`. A site head that changes no vendored file moves nothing. A bump regenerates `tests/fixtures/web-audit-divergences.toml`, so each divergence lands as an entry owned by its site PR, and opens or updates one PR from `bot/web-audit-bump`. | `.github/workflows/web-audit-drift.yml` runs `sync-web-audit.sh --check` on every PR. `scripts/release/smoke.sh` refuses a release while the divergence ledger holds an entry or a vendored check binds Unsupported.                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `brettdavies/agent-skills` canon templates (`github-repo-setup`, `rust-tool-release`), pinned at `c30cebff`        | Manual re-vendor PR. Verbatim copies come from a tarball of the pin, skeletons get a three-way merge against the previous pin, and customized derivatives get the upstream hunk by hand.                                                       | Release runbooks (`RELEASES*.md`), the canon-owned `scripts/release/` scripts (`smoke.sh` and `web-parity-gate.sh` are `anc`'s own), the git hooks, `scripts/generate-changelog.py`, `scripts/check-surface-bump.sh`, the workflow callers, the dotfiles-sourced configs, and the other files canon's `canonical-sources.json` lists                                                                                                                                                                                                                         | When `agent-skills-prime`, the session that coordinates canon rollouts, announces a canon change that reaches `anc`.                                                                                                                                                                                                                                                          | `scripts/release/preflight.sh canon-drift` runs agent-skills' `check-canonical-drift.sh` from a tarball of agent-skills `main` and fails on any drifted copy. `preflight.sh all` runs it second.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| this repo's own `main` branch (release artifacts)                                                                  | `scripts/sync-dev-after-release.sh vX.Y.Z` (manual; idempotent; opens a PR against `dev`)                                                                                                                                                      | `Cargo.toml` `[package].version` (in-place line edit), the workspace entries in `Cargo.lock` (refreshed offline), `CHANGELOG.md` (verbatim from `origin/main`), and every path `main` changed since the previous release tag that `dev` left alone (release-prep); paths both branches changed are listed and withheld unless named with `--only PATH` or taken with `--include-contested`, and a path where `main` has the previous tag's copy or one `dev` ever had is listed as dev-only and never adopted → `dev` via a `chore/sync-dev-after-vX.Y.Z` PR | Run AFTER (1) `release/v*` → `main` PR merges, (2) `git tag vX.Y.Z` pushed, (3) `finalize-release.yml` flips the GitHub Release to `published`.                                                                                                                                                                                                                               | `scripts/release/postflight.sh backport` looks for the backport's subject (`chore(release): sync dev after vX.Y.Z` or `chore(release): backport vX.Y.Z artifacts to dev`) in `origin/dev`'s first-parent history, then for a merged PR to `dev` with that subject, and last, when the tag's crate declares a changelog in `[package.metadata.changelog]`, checks that `dev` carries `main`'s copy of it. Pre-flight checks in the script: working tree clean, not a shallow clone, tag exists locally, tag is reachable from `origin/main`, GitHub Release is not a draft; re-run on an in-sync `dev` is a no-op. `--dry-run` prints the classification, creating no sync branch. |

## Downstream: data flowing OUT of this repo

| Consumer                                                               | Mechanism                                                                                                                                                                                                                                  | What's synced                                                                                                                                                        | Trigger / cadence                                                                                                                                                                                                          | Drift check                                                                                                                                                                                                                                                                                                                                   |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `brettdavies/agentnative-site` (`/coverage` page)                      | site's `scripts/sync-coverage-matrix.sh` `cp`s from `$ANC_ROOT/coverage/matrix.json` (default `$HOME/dev/agentnative-cli`) → `src/data/coverage-matrix.json`                                                                               | `coverage/matrix.json` (`schema_version: "0.1"`), generated here by `anc emit coverage-matrix`, committed as a tracked artifact (not gitignored)                     | Run on the site after this repo bumps the matrix (new audit, registry change, or `Audit::covers()` change).                                                                                                                | This repo's CI (via `cargo test`) runs `test_emit_coverage_matrix_drift_check_passes_on_committed_artifacts`, which invokes `anc emit coverage-matrix --check` and exits non-zero when `docs/coverage-matrix.md` or `coverage/matrix.json` disagree with the registry. Site has no automated drift check; the cli-side gate is authoritative. |
| `brettdavies/agentnative-site` (per-tool scorecards)                   | site's `scripts/regen-scorecards.sh` runs `anc audit --command <bin> [--audit-profile <profile>] --output json` against each registry entry; writes `scorecards/<name>-v<version>.json` in the site repo                                   | Per-tool scorecard JSONs (latest `schema_version`); the `anc` binary embeds `spec_version` at compile time (sourced from the vendored `src/principles/spec/VERSION`) | Run on the site after `anc` is upgraded on the box (`brew upgrade brettdavies/tap/agentnative`); also run on registry changes. Script enforces `MIN_ANC_VERSION` (currently `0.1.3`) unless `--allow-dev-build` is passed. | Site validates scorecard invariants at build time (`bun test` + `bun run build`). Filename owns the canonical version anchor: the actually-installed `anc --version` determines the output filename, so a filename can never lie about which release was scored.                                                                              |
| `brettdavies/homebrew-tap` (formula bump)                              | `.github/workflows/release.yml` → reusable `brettdavies/.github/.github/workflows/rust-release.yml@main` → `homebrew` job fires `repository_dispatch` (`event_type=update-formula`, payload: formula=`agentnative`, version=`X.Y.Z`, repo) | Triggers homebrew-tap to bump the `agentnative` formula and test it                                                                                                  | On every `git tag v*.*.*` push to this repo. Authenticated via `CI_RELEASE_TOKEN` (fine-grained PAT with Contents R+W).                                                                                                    | n/a at this boundary. The bump's success is observable via the homebrew-tap workflow run; bottle-upload back to this repo's Release assets is what triggers the inverse `finalize-release` dispatch (next row).                                                                                                                               |
| `brettdavies/agentnative-cli` (this repo's own `finalize-release.yml`) | Inverse `repository_dispatch` from homebrew-tap's publish workflow (`event_type=finalize-release`)                                                                                                                                         | Formula bump landed on the tap's `main`; `make_latest` flips from `false` → `true` on the GitHub Release, then `warm-main` dispatches CI's warm run on `main`        | Fired by homebrew-tap after the formula bump lands. Idempotent; re-dispatch is safe.                                                                                                                                       | n/a (the flip is observable on the Release page).                                                                                                                                                                                                                                                                                             |
| `crates.io` (`agentnative` crate)                                      | Same `release.yml` → `publish-crate` job, `cargo publish` via OIDC Trusted Publishing (no static token after first publish)                                                                                                                | The compiled crate at the tag's version                                                                                                                              | On every `git tag v*.*.*` push. First publish requires `CARGO_REGISTRY_TOKEN` one-time; subsequent publishes are token-less.                                                                                               | `check-version` job gates the pipeline: tag must match `Cargo.toml` `[package].version` exactly, else release aborts before any publish.                                                                                                                                                                                                      |

## Release / sync orchestration

The full sync graph clusters around two events: **"spec change upstream"** and **"new `anc` release downstream"**.

### When a site release changes `src/data/spec/`

1. **Manual.** Rerun `scripts/sync-spec.sh` here. Diff `src/principles/spec/`. Commit on a feature branch.
2. **Manual.** Propagate any new/changed requirement IDs into `src/audits/*` `Audit::covers()` declarations. The build's
   `dangling_cover_ids` drift detector forces this, so typos surface at `cargo test`, not at render time.
3. **Manual.** If the registry shape or covers map changed, run `cargo run -- emit coverage-matrix` and commit
   `docs/coverage-matrix.md` + `coverage/matrix.json`. The cargo-level `--check` test fails CI otherwise.
4. **Manual on the site.** Once a new `anc` version ships (see next section), rerun
   `agentnative-site/scripts/sync-coverage-matrix.sh` to pick up the new `coverage/matrix.json`.

### When `agentnative-cli` cuts a new `v*` tag

1. **Manual pre-release** (step 3 of `RELEASES.md` § Version carriers). Run `bash scripts/sync-skill-fixture.sh` and
   review the diff. Catches any site-side `skill.json` changes since `dev` was branched. The Rust host map regenerates
   from the JSON on the next `cargo build`, so no manual src edits are needed.
2. **Automatic on tag push.** `release.yml` runs `check-version` → `audit` → `build` (5 targets) → `publish-crate`
   (crates.io OIDC) → `release` (draft GH Release, `make_latest: false`) → `homebrew` (`repository_dispatch` to
   homebrew-tap).
3. **Automatic, inverse.** homebrew-tap tests the formula bump from this Release's archives, lands it with no bottle,
   then dispatches `finalize-release` back to this repo. `finalize-release.yml` flips `make_latest: true` idempotently.
4. **Manual post-release.** Run `scripts/sync-dev-after-release.sh vX.Y.Z` and merge the PR it opens against `dev`.
   Backports the release bookkeeping (Cargo.toml version, Cargo.lock's workspace entries, CHANGELOG.md from main) and
   every release-prep edit `main` made since the previous release tag, so future builds from `dev` report the released
   version and the embedded badge URL points at the right slug. Contested and dev-only paths are listed and withheld (see
   the table above).
5. **Manual on the site.** Run `scripts/regen-scorecards.sh` against the upgraded `anc` (gated by `MIN_ANC_VERSION` =
   `0.1.3`) to refresh per-tool scorecards. Then `scripts/sync-coverage-matrix.sh` if the matrix changed.

#### Release pipeline sequence

```mermaid
sequenceDiagram
    autonumber
    actor Maintainer
    participant CLI as agentnative-cli repo
    participant REL as release.yml
    participant CRATES as crates.io
    participant TAP as brettdavies/homebrew-tap
    participant FIN as finalize-release.yml

    Maintainer->>CLI: git push origin vX.Y.Z (tag)
    CLI->>REL: tag push triggers workflow
    REL->>REL: check-version (tag == Cargo.toml)
    REL->>REL: audit + build (5 targets)
    REL->>CRATES: publish-crate (cargo publish via OIDC)
    CRATES-->>REL: published
    REL->>CLI: create draft GH Release (make_latest: false)
    REL->>TAP: repository_dispatch (event_type=update-formula)
    TAP->>CLI: download + verify the Release's archives
    TAP->>TAP: bump formula, test it, land it (no bottle)
    TAP->>FIN: repository_dispatch (event_type=finalize-release)
    FIN->>CLI: flip make_latest: true (idempotent)
    FIN-->>Maintainer: Release is now "latest"
    Maintainer->>CLI: scripts/sync-dev-after-release.sh vX.Y.Z (manual; PR to dev)
```

### Cadence summary: what's automatic vs manual

| Step                                             | Automation                                                    |
| ------------------------------------------------ | ------------------------------------------------------------- |
| site spec → cli (`sync-spec.sh`)                 | manual; the release checklist runs it and expects no diff     |
| site → cli (`sync-skill-fixture.sh`) update      | manual; CI enforces no-drift via `--check`                    |
| site → cli (`sync-web-audit.sh`)                 | automatic: `web-audit-bump.yml` opens or updates one PR       |
| cli → site (coverage matrix)                     | manual on the site side; CI enforces no-drift on the cli side |
| cli → site (scorecards)                          | manual on the site side                                       |
| cli → crates.io                                  | automatic on `v*` tag push                                    |
| cli → homebrew-tap (formula)                     | automatic on `v*` tag push                                    |
| homebrew-tap → cli (`finalize-release`)          | automatic once the formula bump lands                         |
| cli main → cli dev (`sync-dev-after-release.sh`) | manual after `finalize-release` publishes                     |

## Reference

- [`scripts/sync-spec.sh`](sync-spec.sh): header comment has detailed usage, the `--ref <branch|tag|SHA>` / `SPEC_REF`
  cross-repo coordination surface, `SPEC_REMOTE_URL` / `SPEC_ROOT` env vars, the `gh api` transport, and the
  local-checkout fallback for offline runs.
- [`scripts/sync-skill-fixture.sh`](sync-skill-fixture.sh): header comment covers `--check` mode and CI integration.
- [`scripts/sync-web-audit.sh`](sync-web-audit.sh): header comment lists every vendored path, the pin, and the env vars;
  [`scripts/web-audit-bump.sh`](web-audit-bump.sh) holds the automated bump's decision and report.
- [`scripts/sync-dev-after-release.sh`](sync-dev-after-release.sh): header comment lists pre-flight conditions.
- [`../RELEASES.md`](../RELEASES.md): full release pipeline (branch flow, tag/publish, post-release sync).
- [`../docs/plans/2026-04-23-001-feat-spec-vendor-plan.md`](../docs/plans/2026-04-23-001-feat-spec-vendor-plan.md):
  status: completed. The plan that originated the vendored-spec mechanism.
- The spec's post-frontmatter roadmap (parent of the spec-vendor plan):
  `docs/plans/2026-04-22-002-post-frontmatter-roadmap.md` in `brettdavies/agentnative-spec-archive`.
-

[`../docs/solutions/architecture-patterns/cross-repo-artifact-sync-commit-over-fetch-20260420.md`](../docs/solutions/architecture-patterns/cross-repo-artifact-sync-commit-over-fetch-20260420.md):
the "commit-over-fetch" decision that anchors why `coverage/matrix.json` is a tracked artifact rather than a build-time
fetch. -
[`../docs/solutions/best-practices/cross-repo-artifact-consumption-static-sites-2026-04-21.md`](../docs/solutions/best-practices/cross-repo-artifact-consumption-static-sites-2026-04-21.md):
the consumer-side pattern for the site.
