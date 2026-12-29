<!-- Canonical version: 2026.12.21 (generic) -->
# Pre-release verification: `agentnative`

Operational pre-flight checklist. Walk it before step 1 of
[`RELEASES.md` § Releasing dev to main](./RELEASES.md#releasing-dev-to-main), the cut: it gates the `release/v<version>`
branch, not the daily dev integration. The automated gates (`scripts/release/preflight.sh all`) run at step 3, against
the committed release branch, because the mechanics checks read the bumped version and the release tree; the cut runs
the drift gate itself before it branches. Each box is an explicit go/no-go. If any item is unchecked or red, hold the
release.

CI (fmt, clippy, test, cargo-deny, skill-fixture-drift, Windows-compat) catches mechanical regressions inside this repo.
This checklist covers what CI structurally can't:

- Breaking changes to the scorecard JSON that downstream consumers must adapt to.
- Real-world behavior against external CLIs (CI only dogfoods `anc` against itself).
- Distribution paths that only exercise on real artifacts (cross-compile binaries, a skill install from anc.dev into a
  real destination, `cargo install` from a clean machine).
- What `agentnative-site` needs to know about a release, and which spec version the release vendors. The site pins `anc`
  by release and catches up after it, so a release here never waits for the site.

Post-tag verification (`release.yml` → homebrew-tap → `finalize-release.yml` → crates.io) lives in
[`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md). The tag push happens AFTER the release-branch cut and the
PR-to-main merge, so verification of the tag-triggered pipeline is post-flight, not pre-flight.

## Quick start: run the automated gates

Most of this checklist can run from one script. Build the release binary first
(`cargo build --release`), then:

```bash
scripts/release/preflight.sh all
```

`all` runs `canon-drift`, which needs `jaq`, `tar`, and `gh` logged in with read access to `brettdavies/agent-skills`.

The preflight script (`scripts/release/preflight.sh`) is **project-authored**: the shared scaffolding (gate helpers,
1Password reads, `shred -u` tempdir cleanup, subcommand dispatch, canon-drift, surface, changelog-sections, semver and
mechanics gates) is vendored from the `github-repo-setup` skill's skeleton, and the project-specific smoke body lives in
a sibling script (`scripts/release/smoke.sh`) that the roster delegates to, as it delegates drift to the vendored
`scripts/release/drift.sh`. `all` runs the drift gate first, since nothing else matters while `main` holds changes `dev`
never received, and canon-drift second. The recipes in the sections below document what each gate verifies and serve as
the manual fallback when running by hand.

Sub-commands let you re-run one section in isolation:

| Sub-command          | What it checks                                                                                                                                                                                         | Source of truth                                                |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- |
| `drift`              | Commits on `main` that `dev` lacks, `.github/` parity, lockfile packages `main` has newer                                                                                                              | `scripts/release/drift.sh`                                     |
| `canon-drift`        | Every vendored copy against agent-skills' template for it, through agent-skills' `check-canonical-drift.sh` run from a tarball of its `main`; fails on any drifted copy or any canon it could not read | agent-skills `main`, via `gh`                                  |
| `surface`            | Commits since the last release reached `dev`, files changed since the last tag, breaking markers                                                                                                       | `git log`, `git diff`                                          |
| `smoke`              | Schema parity, multi-target audit runs, scorecard validation, negative control, web divergence ledger                                                                                                  | `scripts/release/smoke.sh`                                     |
| `mechanics`          | Version, lockfile, toolchain age, advisories, leak check, unguarded docs, diff-B, migration guide                                                                                                      | `Cargo.toml`, `CHANGELOG.md`, `cargo deny`, `guarded-paths.sh` |
| `changelog-sections` | No PR merged into `dev` since the last release leaves its changelog entry to its title for want of a `## Changelog` section                                                                            | `generate-changelog.py --audit-sections`, `gh`                 |
| `semver`             | cargo-semver-checks against the release type the version bump claims over the last `v` tag                                                                                                             | `cargo semver-checks`                                          |
| `all`                | Every above sequentially, drift first                                                                                                                                                                  |                                                                |

Flags:

- `--smoke-home PATH`: reuse an existing seeded `$SMOKE_HOME` instead of creating + seeding; it is never shredded
- `--no-cleanup`: after exit, keep the `$SMOKE_HOME` a gate seeded (default: shred it)
- `--tag TAG`: override `LAST_TAG` resolution (default: the newest `v[0-9]*` tag)

An exported `SMOKE_HOME` is reused like `--smoke-home` and never shredded. A home that is reused, or kept by
`--no-cleanup`, holds its seeded credentials until you shred it.

`anc` is a single-binary CLI with no deployed HTTP surface, so `scripts/release/surface-smoke.sh` is not vendored.
Under `all` the surface-smoke gate skips; the `surface-smoke` sub-command, asked for by name, fails, since a by-name run
asks for a verdict.

**A delegated gate that never finished fails.** A `smoke.sh` or `drift.sh` run killed partway, one that exits without
writing its `<pass> <fail> <skip>` result, and one whose result holds no pass and no failure each fail the gate, and each
failure ends on a `fix:` line. `drift.sh` is required wherever `origin/dev` exists: a missing or non-executable copy
fails the drift gate.

After `git push origin vX.Y.Z` triggers the release pipeline, run
[`scripts/release/postflight.sh all`](./RELEASES-POSTFLIGHT.md) to verify the downstream chain.

## Establish the surface

Everything below assumes you know what's changing. Run this first.

Driven by `scripts/release/preflight.sh surface`.

```bash
LAST_TAG=$(git tag --list 'v[0-9]*' --sort=-version:refname | head -n 1)
# The commit that synced the tag back into dev opens dev's window.
SINCE=$(git log origin/dev --format='%H %s' \
  | grep -E -m1 "^[0-9a-f]+ chore\(release\): (sync dev after|backport) ${LAST_TAG//./\\.}( |$)" | cut -d' ' -f1)
git log "$SINCE..origin/dev" --oneline                          # commits going out
# An empty pattern matches every path, so each check that reads GUARDED stops on its `:?` guard when it is empty.
GUARDED="$(scripts/release/guarded-paths.sh)"
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z "$LAST_TAG" origin/dev --name-only \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -Ev "$GUARDED"      # file-level scope: what ships
git diff "$LAST_TAG" origin/dev -- src/scorecard/               # JSON-shape surface
git log "$SINCE..origin/dev" --grep '^[a-z]\+\(([^)]*)\)\?!:' --oneline   # Conventional-Commits breaking markers, scoped or not
```

Every release squash-merges into `main`, so the tag shares no recent history with `dev`, and a log from the tag counts
`dev`'s whole past. The window opens at the commit that synced the tag back into `dev`, whose subject reads
`chore(release): sync dev after vX.Y.Z`. The file list compares trees, so it reads from the tag directly, minus the
guarded set `dev` carries but never ships. With no commit syncing the tag back, `preflight.sh surface` SKIPs, and the
surface is `origin/main..origin/dev`.

The previous release branch took `dev` before that sync commit merged, so a PR that merged between the cut and the sync
went out in neither release, and the log above does not show it. `generate-changelog.py` reads it: it also reads the PRs
between the sync commit before that one and this one, and leaves out every PR `CHANGELOG.md` already lists. When this
sync commit is the first, it reads the PRs after the newest one the previous section cites instead, and a previous
section that cites no PR, such as hand-written notes, carries nothing over. The generated section is the complete list,
and a breaking PR merged in that gap appears in its `### Breaking changes` rather than in the tally. No section cites a
PR the previous release left out of its notes on purpose either, so it comes back in this section. Leave it out the same
way, unless this release ships what it describes. Then its bullet stays, and any wording that says the change is held
back comes out of that PR's own `## Changelog` block before the cut.

A `!:` commit is a cross-check hint only: the PRs' changelog sections set the bump
([`RELEASES.md` § Versioning](./RELEASES.md#versioning)). A `!:` commit whose PR filed no `### Breaking changes` bullet
is a question for its author, not a major on its own.

## Checklist

### Branch drift (main ahead of dev)

Driven by `scripts/release/preflight.sh drift` (delegates to `scripts/release/drift.sh`).

Security PRs, hotfixes, and config edits land on `main` first. The release branch is cut from `main` and then takes
`dev`'s changes, so anything `main` holds that `dev` never received is reverted by the release or collides with it, and
Dependabot raises the same fix again.

<!-- canonical:begin drift-gate -->

- [ ] The previous release's own bookkeeping reached `dev` (gate 0).

  Gate 0 checks the version carriers and `CHANGELOG.md` as the release left them. It fails when a backport never ran;
  run `scripts/sync-dev-after-release.sh v<previous>`, merge its PR, and rerun.

- [ ] Every commit on `main` since the last release has its changes on `dev` (gate 1).

  Gate 1 lists each commit that does not, as `differs` or `missing`. Backport them by PR into `dev` first, merge, and
  rerun.

- [ ] Nothing under `.github/` on `main` is missing from `dev` (gate 2).

  `.github/` reaches `main` through the release, so config that has reached `dev` and not `main` is what this release
  delivers, and the gate counts it. The gate fails on the other direction, where `main` holds workflow or ruleset
  config `dev` never received, and names each path as `missing` or `differs`.

- [ ] No lockfile package resolves newer on `main` than on `dev` (gate 3).

  Gate 3 reads `package-lock.json`, `bun.lock`, and `Cargo.lock`. The one benign case is a version still inside the
  local package manager's release-age window when the advisory is already patched at `dev`'s version.

- [ ] `dev`-newer packages are the routine updates this release ships; the gate counts them and does not list them.

<!-- canonical:end drift-gate -->

### Vendored copies against canon

Driven by `scripts/release/preflight.sh canon-drift`.

`drift` compares `main` with `dev`, so a vendored copy that both branches hold at the same old version passes it. This
gate compares each copy with the template agent-skills keeps for it. It reads the current commit of agent-skills `main`
under `gh`'s own login (the repository is private), extracts that commit's tarball into a temporary directory that the
script removes on exit, and runs that tree's `github-repo-setup/scripts/check-canonical-drift.sh --json` on this
repository. The check runs with only `PATH`, `HOME`, and `TMPDIR`, so no token variable reaches it, but it runs as the
caller with the caller's home and network: it can read and write what that home holds, `gh`'s stored login included, so
the gate trusts agent-skills `main` as it trusts a checkout of it. The gate prints the canon commit it compared with.

- [ ] Every present copy is in sync, a skeleton, absent, or declared `canonical: repo-owned`.

  A copy that differs from its source fails the gate, which names the file, the stamp the copy carries, and the stamp
  canon carries. Refresh it from its source, or mark the lines the repository keeps: `canonical:repo-begin` and
  `canonical:repo-end` around lines that differ in a `normalized` or `section` entry. A `verbatim` entry compares bytes
  and reads no region, so a file in one that keeps a difference declares `canonical: repo-owned` in its first 10 lines,
  with the reason on the same line. `repo-owned` stops the check from comparing that file at all.

- [ ] The check read every source it needs.

  Four of canon's sources are files in the maintainer's home (the markdownlint config, the editorconfig, the
  gitattributes block, and the PR template), which the check reads from the machine it runs on, not from the tarball.
  A source it cannot find reports `source-missing`, which fails this gate although the check's own exit code does not.
  A canon the gate could not fetch (not logged in to `gh`, no read access, no network, or a fetch still running after
  `CANON_FETCH_TIMEOUT_SECONDS`, 60 by default, on a machine whose `timeout` or `gtimeout` accepts `--foreground`), a
  tarball without the check, and a check that cannot run each fail the gate with a `fix:` line.

### Dependabot preflight

Run before the version is bumped and before the release branch is cut. A release commit that re-resolves `Cargo.lock`
triggers Dependabot's out-of-cycle re-evaluation, so an update still pending at the cut arrives as a PR the moment the
release lands, after the tag it needed to make. Surface what is pending now, so each update merges on `dev` or is
declined first.

- [ ] Trigger the workflow: Actions → "Dependabot Preflight" → "Run workflow" (head = `dev`). The caller is
  `.github/workflows/dependabot-preflight.yml`, a thin caller of the `brettdavies/.github` reusable.
- [ ] Review the `cargo` job's `cargo outdated --workspace --depth 1` report in the run summary; the job runs red while
  any direct dependency has a newer compatible version. For each one, decide: merge an update PR on `dev` now, accept
  the stale version this release, or rule the update out with a `Cargo.toml` constraint.
- [ ] Review the `github-actions` job's pin-drift table. For every drifted action, bump the pinned SHA on `dev` and
  update the trailing `# <version>` comment.
- [ ] (Optional) Have Dependabot open PRs for whatever the preflight surfaced: Insights → Dependency graph → Dependabot
  → "Check for updates". Merge anything that passes CI on `dev`.

### Command-surface contract

The contract is what [`RELEASES.md` § What the contract is](./RELEASES.md#what-the-contract-is) names. Confirm it
against the previous release before tagging; `scripts/check-surface-bump.sh` holds each PR to the same rule.

- [ ] `anc --help` and each subcommand's `--help` list the same subcommands and flags as `$LAST_TAG`'s, plus the
  additions the release's `### Added` names. Every removed or renamed command or flag has a `### Breaking changes`
  bullet starting "Remove" in the release changelog.

### Cross-repo blast radius

- [ ] Scorecard JSON diff: emit a scorecard on `$LAST_TAG` and on `dev` against the same target, `diff` the JSON. Every
  field renamed, removed, or retyped becomes a `### Breaking changes` bullet and every added field an `### Added`
  bullet (consumers feature-detect from these lists).
- [ ] When `schema_version` changes, `agentnative-site` has the release's `### Breaking changes` before the tag. The
  site adds a schema version to its `SUPPORTED_SCHEMA_VERSIONS` before it moves its `anc` pin, so it catches up on its
  own schedule; the tag does not wait for it.
- [ ] `scripts/sync-spec.sh` with no arguments leaves no diff: `git status --short src/principles/spec/` prints nothing
  after it. A diff means the vendored spec differs from the one at the site's latest release tag, and the scorecard's
  `spec_version` would not name the spec anc.dev serves.
- [ ] The record at `https://anc.dev/skill.json` resolves, and the archive URL it names downloads. Every destination in
  `src/skill_install/skill.json` matches the record's site copy (`scripts/sync-skill-fixture.sh --check`).
- [ ] No web-audit bump is waiting. `web-audit-bump.yml` opens a PR from `bot/web-audit-bump` whenever
  agentnative-site's `dev` head changes a vendored input; merge it to `dev` before the cut. On `dev`, this prints what a
  bump would take right now, or `nothing to bump`, without opening anything:

  ```bash
  bash scripts/web-audit-bump.sh --dry-run
  ```

  It compares the vendored paths and the divergence ledger with `HEAD`, so on the staged release branch, where `HEAD` is
  `main`, it refuses whenever `dev` has changed either since the last release, and its `fix:` line would take that
  change out of the release.

The release binary from `cargo build --release` answers `emit web-checks` for the parity gate; a
`--no-default-features` binary cannot.

### Real-world smoke (multi-target)

Driven by `scripts/release/preflight.sh smoke`, which delegates to `scripts/release/smoke.sh`. Self-dogfood exercises
one CLI shape; this gate covers the rest by spawning third-party binaries the auditor has never seen.

The gate asserts, over a default matrix of six real CLIs spanning every documented `--audit-profile`:

- [ ] `anc emit schema` matches committed `schema/scorecard.schema.json`, the copy consumers validate against.
- [ ] Each target grades to completion: exit code is a verdict (0/1/2) rather than a panic (101) or a signal (128+N),
  the JSON parses with a non-empty result set, and the scorecard echoes back the profile it was asked for.
- [ ] Every emitted scorecard validates against the committed schema (needs `uvx` for `check-jsonschema`; SKIPs without
  it).
- [ ] `tests/fixtures/no-version-flag/noversion` still produces a real `fail` on `p3-must-version` (#55). This is the
  negative control: every other target can come back green whether the auditor works or has stopped auditing, and this
  one cannot.
- [ ] `scripts/release/web-parity-gate.sh`: `tests/fixtures/web-audit-divergences.toml` holds no entry and no vendored
  check binds Unsupported. `anc web` must match anc.dev, and either one means it does not yet.

Pass `--targets "name[:profile] ..."` to swap in fresh targets for a given release; a target absent from `PATH` SKIPs
rather than fails, so the gate reports the same way on a dev box and in CI.

Still manual:

- [ ] Shell completions generated by `scripts/generate-completions.sh --check` are current for every supported shell.

### Distribution and install paths

The release builds cross-compiled binaries and the homebrew tap dispatches downstream. None of this runs in
`cargo test`.

- [ ] Last green run of `release.yml` (on this branch or a sibling) cross-compiled all seven targets listed in
  `RELEASES.md` § Tagging and publishing. If the workflow has changed since, dry-run with
  `cargo build --release --target <target>` for each.
- [ ] `anc skill install <host>` for each host slug in `src/skill_install/skill.json`, with `HOME` set to a clean
  temporary directory. Confirms the install reads the live record at `https://anc.dev/skill.json`, downloads the archive
  it names, and passes every check, not just the test fixture.

### Release mechanics sanity

Driven by `scripts/release/preflight.sh mechanics`.

These items duplicate steps in `RELEASES.md` deliberately: easy to skip, expensive to recover from. Confirm explicitly.

- [ ] `Cargo.toml` `version` bumped to the new tag value (`check-version` in `release.yml` enforces this; catch early).
- [ ] `Cargo.lock` regenerated via `cargo update -p agentnative`, committed.
- [ ] Rebuild locally, confirm `anc --version` prints the new tag value.
- [ ] No PR this release carries leaves its changelog entry to its title. Swept, not sampled, by
  `scripts/release/preflight.sh changelog-sections`, which runs `generate-changelog.py --audit-sections`. It reads the
  PRs from `dev`'s history since the previous release, stacked PRs included, and names every one that never offered the
  `## Changelog` section under a title the fallback would print. A section left empty on purpose passes: the generator
  reads it as nothing user-facing.
- [ ] `cargo run -- emit coverage-matrix --check` exits 0; `git status` shows `docs/coverage-matrix.md` and
  `coverage/matrix.json` pristine.
- [ ] The pinned toolchain's release is ≥3 days old (supply-chain quarantine), counted from the release date of the
  stable that `rust-toolchain.toml` names, not from the day the repo bumped it. The `mechanics` gate reads the
  `released YYYY-MM-DD` comment in that file. If the pinned release is inside the window, hold or revert the pin before
  tagging.
- [ ] No unmerged dependency advisories from `cargo deny check advisories`. The full local pre-push check
  (`scripts/hooks/pre-push`) mirrors CI; run it explicitly before pushing the release branch.
- [ ] The `Release matrix check` run of the newest pull request merged to `dev` that ran the check is green.
  `gh run list --workflow release-matrix-check.yml --event pull_request --limit 10 --json headBranch,conclusion,createdAt`
  lists each run with its branch; read the newest whose branch `gh pr list --base dev --state merged --limit 20` shows
  merged. A run on a branch that has not merged says nothing about the tree `dev` will tag. The tag's build is the
  release's one build of the cross-compiled targets, and nothing builds them for the release branch. No ruleset requires
  the check, because it is path-filtered and a required context that never reports leaves a PR pending, so a dependency
  or toolchain PR can merge with it red. `gh workflow run release-matrix-check.yml --ref release/v<version>` rehearses
  the matrix on the release branch when the release wants one.
- [ ] `scripts/release/cut-release-branch.sh` exited 0, so its check A held: the staged tree equals `origin/dev`'s apart
  from the version carriers and the guarded paths. A cherry-pick release runs the triple diff in `RELEASES.md` §
  Exception: cherry-pick instead, with `HEAD..origin/dev` filtered by the guarded set (not all of `docs/`, since a
  directory that ships to `main` would hide a missed pick).
- [ ] **Leak check before pushing the release branch.** No guarded path may be added or modified in the diff vs
  `origin/main`. The cut's check B screens the staged tree, and `preflight.sh mechanics` screens the committed branch;
  both resolve the set from `.github/workflows/guard-main-docs.yml` via `scripts/release/guarded-paths.sh`, so never
  restate the pattern inline. `--diff-filter=ACMR`, because a release that removes a guarded doc `main` still carries
  lists the removal too, and that is cleanup, not a leak. If cherry-picks pulled in guarded paths via rename detection,
  resolve per `RELEASES.md` § Cherry-pick conflicts on guarded paths.

  ```bash
  # An empty pattern matches every path, so each check that reads GUARDED stops on its `:?` guard when it is empty.
  GUARDED="$(scripts/release/guarded-paths.sh)"
  : "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z origin/main..HEAD --diff-filter=ACMR --name-only \
    | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E "$GUARDED" && echo "LEAKED: reset and redo" || echo "(clean)"
  ```

- [ ] **Every doc this release adds to `main` is meant to ship.** The leak check is blind to a category nobody
  registered. The cut's check D and `preflight.sh mechanics` list the unguarded additions, as does the command below;
  each one needs a reason to ship, or it gets registered in the workflow's `extra_paths` and removed from the branch.
  `--no-renames` lists a doc moved from one `main` carries as added, where rename detection would report it as a rename
  and the `A` filter would drop it.

  ```bash
  : "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z --no-renames origin/main..HEAD --diff-filter=A --name-only \
    | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E '(^docs/|\.md$)' | LC_ALL=C grep -Ev "$GUARDED"
  ```

- [ ] `CHANGELOG.md` versioned section has no `[Unreleased]` placeholder and matches the bumped version.
- [ ] **The version is the one the changelog sections call for.** `scripts/release/cut-release-branch.sh` prints the
  version `scripts/generate-changelog.py --bump` computes beside the one it was given
  ([`RELEASES.md` § Versioning](./RELEASES.md#versioning)); a difference is the maintainer's call, made before the
  release commit.
- [ ] **A 1.0+ release that keeps its major ships a migration guide for its breaking changes.**
  `scripts/release/preflight.sh mechanics` fails a release whose changelog carries `### Breaking changes` when it keeps
  the previous tag's major and has no `docs/migrating/v<version>.md`, or one that is empty or that git does not track.
  A 0.x release needs no guide.
- [ ] **The public API change fits the version bump.** `scripts/release/preflight.sh semver` runs cargo-semver-checks
  against the release type the bump itself claims, with the last `v` tag as its baseline, so a break shipped without
  the bump it needs fails here rather than downstream. Before 1.0 the positions shift as Cargo reads them: a `0.y`
  middle-number bump is the breaking one and a last-number bump a minor. Skips cleanly when cargo-semver-checks is
  absent.

### Post-tag verification

Post-tag verification lives in [`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md): tagging happens **after** the
release-branch cut and PR-to-main merge, so verification of the tag-triggered pipeline (`release.yml` → homebrew-tap →
`finalize-release.yml` → crates.io publish → fresh-machine install smokes) is post-flight, not pre-flight. Run
`scripts/release/postflight.sh all` immediately after `git push origin vX.Y.Z`.

## Related docs

- [`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md): runs AFTER the tag push to verify the downstream pipeline.
- [`RELEASES.md`](./RELEASES.md): operational runbook this checklist gates.
- [`RELEASES-RATIONALE.md`](./RELEASES-RATIONALE.md): release-flow rationale.
- [`CLAUDE.md`](./CLAUDE.md) § Scorecard JSON fields: consumer-facing JSON contract reference.
