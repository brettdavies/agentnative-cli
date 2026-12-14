<!-- Canonical version: 2026.12.14 (generic) -->
<!-- canonical: version-scheme semver -->
# Releasing `agentnative`

Operational runbook. Rationale lives in [`RELEASES-RATIONALE.md`](./RELEASES-RATIONALE.md). Pre-cut go/no-go checklist
lives in [`RELEASES-PREFLIGHT.md`](./RELEASES-PREFLIGHT.md); post-tag verification lives in
[`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md).

```text
feature branch → PR to dev (squash merge)
              → overlay dev's tree onto a release/* branch cut from main
              → PR to main (squash merge)
              → tag push triggers crates.io publish + GitHub Release + Homebrew dispatch
```

Direct commits to `dev` or `main` are not permitted: every change has a PR number in its squash commit message.

## Branches

| Branch                                 | Role                                    | Lifetime                                    | Protection                           |
| -------------------------------------- | --------------------------------------- | ------------------------------------------- | ------------------------------------ |
| `main`                                 | Production. Only release commits.       | Forever.                                    | `.github/rulesets/protect-main.json` |
| `dev`                                  | Integration. All feature PRs land here. | Forever. Never delete.                      | `.github/rulesets/protect-dev.json`  |
| `feat/*`, `fix/*`, `chore/*`, `docs/*` | Feature work.                           | One PR's worth. Auto-deleted on merge.      | None. Squash into dev freely.        |
| `release/*`                            | Head of a dev → main PR.                | One release's worth. Auto-deleted on merge. | None.                                |

→ Rationale: [`RELEASES-RATIONALE.md` § Branching model](./RELEASES-RATIONALE.md#branching-model).

## Daily development (feature → dev)

```bash
git checkout dev && git pull
git checkout -b feat/short-description
# ... work ...
git push -u origin feat/short-description
gh pr create --base dev --title "feat(scope): what changed"
# CI passes → squash-merge (PR_BODY becomes the dev commit message)
```

- **Commit style**: [Conventional Commits](https://www.conventionalcommits.org/).
- **PR body**: follow `.github/pull_request_template.md`. See [§ PR body](#pr-body).
- **PR body prose scrub**: see [§ Prose scrubbing](#prose-scrubbing).

### Dev-direct exception

Paths that live only on `dev` and never ship to `main` can be committed directly to `dev` without a feature branch or
PR. The `guard-main-docs` workflow blocks them from `main` PRs regardless. The exception applies to:

- Engineering docs: `docs/brainstorms/`, `docs/ideation/`, `docs/plans/`, `docs/research/`, `docs/reviews/`,
  `docs/solutions/`, and anything under `.context/`.
- Prose-check stack: `styles/`, `.vale.ini`, `scripts/prose-check.sh`.

The standard feature → PR → squash-merge flow remains required for everything else, including consumer-facing markdown
(README, AGENTS, CONTRIBUTING, CHANGELOG, in-repo runbooks).

## PR body

Every PR (feature, fix, docs, release) uses `.github/pull_request_template.md` verbatim. Six required sections, in
template order, no inventions: `## Summary`, `## Changelog`, `## Type of Change`, `## Related Issues/Stories`,
`## Testing`, `## Files Modified`. The template's other sections (`## Key Features`, `## Benefits`,
`## Breaking Changes`, `## Deployment Notes`, `## Screenshots/Recordings`, `## Checklist`, `## Additional Context`) are
optional: fill `## Breaking Changes` when the PR carries a `### Breaking changes` entry, delete the rest when they do
not apply.

- **No explainer prose anywhere in the body.** User-facing substance only.
- **Summary describes the net diff only**: what merged `main` looks like vs the base branch. Not commit history,
  intermediate state, or cherry-pick mechanics.
- **Zero verification artifacts in the body.** No triple-diff stats, leak-check output ("`guard-main-docs` runs clean"),
  patch-id cherry-check counts, pre-push gate results, CI status, or prose-scrub findings. Anomalies get fixed before
  push, not audit-trailed.
- **Changelog** subsections (`### Breaking changes` / `### Added` / `### Changed` / `### Deprecated` / `### Fixed` /
  `### Documentation`, the six headings of [§ Versioning](#versioning)): 1-5 bullets each, delete empty subsections,
  each bullet starts with a verb. A `## Changelog` heading left standing with no bullets under it says the PR ships
  nothing user-facing, and `generate-changelog.py` adds nothing for it, whatever the PR title says.
- **Type of Change**: one checkbox. Prefer `feat`/`fix` over `chore` for any user-observable change.
- **Related Issues/Stories**: four labels (`Story:` / `Issue:` / `Architecture:` / `Related PRs:`). All four required
  even when empty (`- None.` / `n/a`).
- **Files Modified**: four sub-headers (`Modified` / `Created` / `Renamed` / `Deleted`). All four required even when
  empty.
- **No AI attribution** in commits or PR bodies.
- **No hard line wraps**: one logical line per paragraph or bullet.

→ Rationale: [`RELEASES-RATIONALE.md` § PR body conventions](./RELEASES-RATIONALE.md#pr-body-conventions).

## Versioning

The marked lines below are github-repo-setup's SemVer section of `references/versioning.md`, which the drift check
compares, and line 2 declares the scheme. The text inside each repo region is anc's own.

<!-- canonical:begin versioning-semver -->

This repo follows [SemVer 2.0.0](https://semver.org/). Its version comes from its changelog: every PR files each
user-facing change under one of the six headings below, and a release takes the highest bump any of its PRs calls for.
The rules cover only the surfaces § What the contract is names.

### What the contract is

<!-- canonical:repo-begin contract -->

anc's public API is its machine contract:

- **Invocation:** the subcommands (`audit`, `emit`, `skill`, `completions`, and `web`), their flags and positional
  forms, the bare `anc <path>` form that runs `audit`, the bare `anc <network target>` form that runs `web` under the
  rule in [README § Auditing a Website](./README.md#auditing-a-website), and every environment variable `anc --help`
  lists. A `--no-default-features` build leaves out `web`, its `anc emit web-*` readers, and that second bare form.
- **Exit codes:** the table in [`AGENTS.md`](./AGENTS.md#exit-codes).
- **Structured output:** the scorecard `--output json` prints, as `schema/scorecard.schema.json` describes it and
  `anc emit schema` prints it; the error envelope `--output json` writes to stderr, with its closed `reason` and
  `next_step.action` sets ([README § Errors under `--output json`](./README.md#errors-under---output-json)); the
  `warning: <code>: <message>` form and closed code set of a web run's stderr warnings
  ([README § Auditing a Website](./README.md#auditing-a-website)); and the `coverage/matrix.json` that
  `anc emit coverage-matrix` writes.
- **Identifiers:** the requirement IDs (`p{N}-{level}-{key}`) and audit IDs a scorecard carries, and the four
  `--audit-profile` values.
- **Configuration:** the `.anc.toml` settings [README § Configuration](./README.md#configuration-anctoml) documents.
- **Skill install:** the host names `anc skill install` accepts.
- **Library:** the `web_audit` module, the crate's one documented public module. Every other module is hidden from the
  docs and carries no promise.

Text-mode output, help text, colors, evidence wording, and the verdict an audit reaches for a given tool are not
contract: an audit that grades more accurately ships under `Changed` or `Fixed`. The one text-mode exception is the
plain `anc --version` line, `anc X.Y.Z`, which scripts parse.

<!-- canonical:repo-end -->

### The six headings

| Heading            | Holds                                                                   | Bump  |
| ------------------ | ----------------------------------------------------------------------- | ----- |
| `Breaking changes` | a contract surface removed, renamed, or retyped, or its meaning changed | major |
| `Added`            | a new contract surface                                                  | minor |
| `Changed`          | a visible change outside the contract                                   | patch |
| `Deprecated`       | a contract surface marked for removal                                   | minor |
| `Fixed`            | behavior brought back to the documented contract                        | patch |
| `Documentation`    | documentation only                                                      | patch |

`generate-changelog.py` writes them in this order and any other heading after them. A contract removal is a
`Breaking changes` bullet that starts with "Remove"; a removal outside the contract goes under `Changed`, or is left
out. Removals ship when they are ready, with no deprecation schedule. A `type!:` commit is a prompt to check the PR's
sections, never the bump itself.

### The bump

`scripts/generate-changelog.py --bump` prints the next version from the PRs merged since the last release, and
`cut-release-branch.sh` prints it beside the version the cut is given:

- The highest heading among their sections sets the bump.
- A `rust-version` raised since the last tag is a minor-level change, so it lifts a patch to a minor. A Rust repo's
  `rust-version` equals the toolchain `rust-toolchain.toml` pins, and CI's MSRV job builds on exactly that version.
- Before 1.0, a major or a minor moves the middle number and a patch moves the last: `0.4.2` becomes `0.5.0` or `0.4.3`.
  This is stricter than Cargo's convention on purpose: an addition never ships as a last-number bump, so a `^0.y`
  dependent receives only fixes until it opts in.
- From 1.0, when the sections call for a major, the release agent asks the maintainer: a major, or a minor under the
  small-break exception. A 1.0+ release that keeps its major and carries `### Breaking changes` ships
  `docs/migrating/v<version>.md`, and preflight fails it without that guide. The guide, the PR body, and the changelog
  say what changed and how to move to the new behavior, never the version the release could have been.
- A workspace member whose `[package.metadata.changelog]` table sets `breaking_bump = "minor"` computes a minor where
  `### Breaking changes` calls for a major, so `generate-changelog.py --bump --crate <name>` prints the next minor and
  the release agent asks no question. Set it on a binary crate only: a library crate keeps the default, `"major"`, since
  after 1.0 Cargo's `^1` accepts every 1.x and a break shipped in a minor breaks its dependents' builds. A repo that sets
  it states the rule in its Overrides block.

### Overrides

<!-- canonical:repo-begin overrides -->

None: anc follows the bump, the pre-1.0 rule, and the MSRV rule as written.

<!-- canonical:repo-end -->

<!-- canonical:end versioning-semver -->

## Releasing dev to main

Before cutting a release branch, walk [`RELEASES-PREFLIGHT.md`](./RELEASES-PREFLIGHT.md) end-to-end. Any unchecked item
holds the release.

Engineering docs (`docs/plans/`, `docs/solutions/`, `docs/brainstorms/`, `docs/reviews/`) live on `dev` only.
`guard-main-docs.yml` blocks them from reaching `main`, and `guard-release-branch.yml` rejects any PR to main whose head
isn't `release/*`.

**Branch naming**: `release/v<version>` or `release/v<version>-<slug>` (e.g. `release/v0.1.0`,
`release/v0.2.0-python-checks`). The `v<version>` prefix is required: `scripts/generate-changelog.py` extracts the
version from the branch name.

`main` and `dev` share only an ancient merge-base: every release squash-merges into `main`, so the two branches diverge
in history even as their content converges. Reconciling that with a merge, or a branch cut from `dev`, produces a pile
of rename/delete and lockfile conflicts that are artifacts of the lineage, not of the content shipping. The release
branch is therefore built as a **clean descendant of `main`** with `dev`'s tree overlaid on top, asserting the desired
end-state directly. `scripts/release/cut-release-branch.sh` builds it:

```bash
# 1. Build the branch: drift gate, branch from main, overlay dev's tree, strip the
#    guarded paths, generate CHANGELOG.md, and run checks A, B, and D. Stops
#    before committing; --dry-run prints the plan and touches nothing.
scripts/release/cut-release-branch.sh 0.2.0

# 2. Bump the version carriers and refresh the generated artifacts, in the order
#    § Project specifics lists.

# 3. Commit the overlay as one commit sitting directly on top of main, then run the
#    preflight gates against it.
git add -A
git commit
cargo build --release
scripts/release/preflight.sh all

# 4. Push and open the PR. Scrub the body in /tmp/ first. Under its `- Issue:` label, add each
#    `Fixes #N` line step 1's changelog run printed as a sub-bullet, or write `n/a` for `none`.
git push -u origin release/v0.2.0
gh pr create --base main --head release/v0.2.0 --title "release: v0.2.0" --body-file /tmp/body.md
```

The release PR repeats those references because GitHub honors a closing keyword only when its PR merges into the default
branch: a feature PR's `Fixes #N` does nothing on its merge into `dev`, and the issue closes when the release PR merges
into `main`. An `unread:` line names PRs GitHub did not return: read each one and add what it closes. When the cut's
output is gone, `scripts/generate-changelog.py --from-dev-prs --dry-run --tag v<version>` on the release branch prints
the references again and writes nothing. It exits 1 when the branch's changelog section differs from what the PR bodies
produce, and prints the references either way. It exits 70 when the run crashes before it can compare.

The script asserts `dev`'s tree onto the `main` base with `git read-tree -u --reset`, one operation that carries the
deletions too, so a file `main` carries and `dev` deleted or moved cannot ship. It strips the paths `guard-main-docs`
forbids, resolved from the workflow by `scripts/release/guarded-paths.sh` rather than from any restated copy, and writes
`CHANGELOG.md` with `scripts/generate-changelog.py --from-dev-prs --tag v<version>`. The overlay commit carries no
per-PR history, so the section is built from the PRs merged into `dev` since the previous release; scrub it per § Prose
scrubbing, fixing findings on the upstream PR bodies and regenerating, never by hand. Then it runs three checks:

| Check                                    | Asserts                                                                                                                                                                           | On failure                                                                                                     |
| ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| A: staged tree vs `origin/dev`           | nothing differs but the version carriers (`Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`) and the stripped guarded paths                                                              | fails, naming each unexpected path                                                                             |
| B: guarded paths vs `origin/main`        | no guarded path is added or modified (`--diff-filter=ACMR`, so removing a guarded doc `main` still carries reads as cleanup, not a leak)                                          | fails, naming each leak                                                                                        |
| D: unguarded docs added to `origin/main` | every added `docs/` entry or markdown file is meant to ship (`--no-renames`, so a doc moved from one `main` carries lists as added rather than as a rename the filter would drop) | reports, never fails: each needs a reason to ship, or registering in the workflow's `extra_paths` and removing |

The worktree must be clean before it runs, because the overlay resets the index and working tree. Only exit 0 leads to
step 2:

| Exit | Meaning                                                                                    | Next                                                                                          |
| ---- | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| 0    | The branch is staged and every check passed; the script prints the commit steps.           | Step 2.                                                                                       |
| 1    | The drift gate, the changelog step, or a check failed.                                     | Never commit the branch. A drift failure stops before branching; any other recovers as below. |
| 2    | Setup error: a dirty worktree, an unknown ref, a missing tool, or no guarded-path pattern. | Fix what it names. Only the guarded-path error stops after branching; it recovers as below.   |

A cut that stopped after branching, at a failed check or at any failing step, leaves the overlay staged on the release
branch and prints the way back instead of the commit steps. The worktree was clean when the cut started, so everything
staged is the script's own output, and discarding it loses nothing:

```bash
git checkout -f dev
git branch -D release/v0.2.0
```

Then fix the cause and re-run; the script refuses the dirty worktree a failed cut leaves behind.

The result is a single commit whose diff against `main` is the release, with `main` as an ancestor, so the PR merges
with zero conflicts. The merge publishes nothing: no workflow in this repo triggers on a push to `main`, and every
artifact comes from the annotated tag (see [§ Tagging and publishing](#tagging-and-publishing)). Merge and tag in one
sitting, so `main` never documents a version that has no release to install. Auto-delete removes `release/v0.2.0` from
the remote on merge. `dev` is untouched.

→ Rationale (why overlay, not merge; why cut from `main`):
[`RELEASES-RATIONALE.md` § Branching model](./RELEASES-RATIONALE.md#branching-model). CHANGELOG mechanics:
[`RELEASES-RATIONALE.md` § CHANGELOG generation](./RELEASES-RATIONALE.md#changelog-generation).

### Exception: cherry-pick

The overlay is the release construction for every repo on this flow. Cherry-picking the dev squash-commits onto the
`origin/main` base is the exception, kept for a repo that has a stated reason it cannot overlay (record it under
[Project specifics](#project-specifics)); the per-PR changelog is not such a reason, since `--from-dev-prs` builds it
from `dev` either way. When cherry-picking, run the triple-diff verification:

```bash
# 1. Nothing on main that dev never received, then branch from main, NOT dev.
scripts/release/drift.sh
git fetch origin
git checkout -B release/v0.2.0 origin/main

# 2. List the dev commits not yet on main.
git log --oneline dev --not origin/main

# 3. Cherry-pick the ones to ship. Docs commits stay on dev.
git cherry-pick <sha1> <sha2> ...

# 4. Triple-diff verification. An empty pattern matches every path, so each
#    check that reads GUARDED stops on its `:?` guard when it is empty. Each
#    listing is NUL-delimited (-z) so git quotes no name.
GUARDED="$(scripts/release/guarded-paths.sh)"

git diff origin/main..HEAD --stat                                              # A: ship surface
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z HEAD..origin/dev --name-only \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -Ev "$GUARDED" || echo "(none)"  # B: no missed picks
git diff origin/dev..origin/main --stat | tail -5                              # C: phantom-commits sanity

# Re-confirm no guarded paths leaked. --diff-filter=ACMR for the same reason as the
# overlay's check B: a deletion of a guarded path main still carries is cleanup, not a
# leak, and an unfiltered grep aborts a correct release over it.
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z origin/main..HEAD --diff-filter=ACMR --name-only \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E "$GUARDED" \
  && echo "LEAKED: reset and redo" || echo "(clean)"

# D: what this release ADDS to main (see the overlay's check D for why).
# `--no-renames` lists a doc moved from one main carries as added; rename detection
# would report it as R, and the A filter would drop it.
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z --no-renames origin/main..HEAD --diff-filter=A --name-only \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E '(^docs/|\.md$)' | LC_ALL=C grep -Ev "$GUARDED" || echo "(none unguarded)"

# Patch-id cherry check (noisy in squash-merge workflow; triage per-line).
git cherry HEAD origin/dev | grep '^+' || echo "(none)"
```

Cherry-picks of PRs that touched guarded paths hit modify/delete or rename/delete conflicts, since those paths live on
`dev` but are blocked from `main`; resolve them per the next section. Then generate the changelog the way the cut script
does (`scripts/generate-changelog.py --from-dev-prs --tag v0.2.0`), and finish with steps 2 to 4 of the overlay
procedure.

→ Triple-diff false-positive triage:
[`RELEASES-RATIONALE.md` § Triple-diff verification](./RELEASES-RATIONALE.md#triple-diff-verification).

### Cherry-pick conflicts on guarded paths

Cherry-picks of feature PRs that touched `docs/plans/` / `docs/brainstorms/` / `docs/ideation/` / `docs/reviews/` /
`docs/solutions/` / `.context/` files will hit modify/delete conflicts on the release branch. Those paths exist on `dev`
but are blocked from `main` by `guard-main-docs.yml`, so the cherry-pick sees them as "deleted in HEAD, modified in
`<commit>`". A PR that renames such a file (e.g., a repo-wide noun rename) also produces rename/delete conflicts on the
same paths.

Resolution (the standard `git rm` is denied by repo policy; use the plumbing form):

```bash
# An empty pattern matches every path, so `:?` stops the listing if the helper printed nothing.
GUARDED="$(scripts/release/guarded-paths.sh)"
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z --name-only --diff-filter=U \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E "$GUARDED" | while IFS= read -r p; do
  p=${p//$'\001'/$'\n'}   # the listing carries a newline inside a name as \001
  # ./ keeps a name that starts with a dash from reading as an option to any trash.
  # A DD conflict has no file to trash. -L covers a dangling symlink, which --remove would stage.
  { [ ! -e "$p" ] && [ ! -L "$p" ] || trash "./$p"; } && git update-index --remove -- "$p"
done
git cherry-pick --continue --no-edit
```

The order matters: while a file is still on disk, `git update-index --remove` stages its content as an addition,
and the guarded path ships in the release commit. A conflict on any path outside the guarded set stays unmerged,
and `--continue` stops on it for a person to resolve.

If `--continue` still lists a guarded path, trash its file if one is on disk, run `git update-index --remove -- <path>`,
and run `--continue` again.

Repeat per conflicting commit. After all picks land, run `git ls-files docs/plans/ docs/brainstorms/`. If anything
remains, drop it with the same two-step pattern and commit as
`chore(release): drop stray plan spikes from cherry-pick rename detection` before the leak check. Rename detection
occasionally re-adds a path under the rename target's new name; the post-pick `ls-files` check catches that.

## Tagging and publishing

After the `release/v<version> → main` PR merges, tag and push:

```bash
git checkout main && git pull
git tag -a -m "Release v0.2.0" v0.2.0
git push origin main --tags
```

Always use annotated tags (`-a -m`), and tag `main`'s head. The tag push runs `.github/workflows/release.yml`, which
compiles nothing: its `Dispatch v<version>` run dispatches the release onto `main`, so the build restores the caches the
previous release saved there. The dispatched run, titled `Release v<version>`, calls the reusable
`brettdavies/.github/.github/workflows/rust-release.yml@main` and runs:

| Step                  | What                                                                                                                                                                                                                                                                                            |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `validate-inputs`     | Refuse a tag that is not `v<major>.<minor>.<patch>`, one that does not exist, and one whose commit is not the commit the run checked out, `main`'s head, before anything builds (gate).                                                                                                         |
| `check-version`       | Verify the tag matches `Cargo.toml` version (gate).                                                                                                                                                                                                                                             |
| `audit`               | `cargo deny check` (license + advisory + ban).                                                                                                                                                                                                                                                  |
| `build`               | Cross-compile binaries for 7 targets: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`. Each archive includes binary, completions, README, licenses. |
| `sbom`                | Generate a CycloneDX SBOM of `anc` from the tagged lockfile, with a read-only token.                                                                                                                                                                                                            |
| `attest`              | Sign what `build` uploaded, before anything is published: build provenance for all 7 archives and `sha256sum.txt`, and the SBOM against the archives. A failure here or in `sbom` publishes nothing (gate).                                                                                     |
| `publish-crate`       | `cargo publish` to crates.io via Trusted Publishing (OIDC, no static token after first publish).                                                                                                                                                                                                |
| `release`             | Create a **non-draft** GitHub Release with `make_latest: false`. Includes all 7 archives + `sha256sum.txt`.                                                                                                                                                                                     |
| `verify-attestations` | Download every published file and verify it against its attestation with `gh attestation verify --signer-workflow`. A failure withholds the Homebrew dispatch (gate).                                                                                                                           |
| `homebrew`            | Dispatch `update-formula` to `brettdavies/homebrew-tap` (formula name: `agentnative`, installs `anc`).                                                                                                                                                                                          |

The tap's formula installs this release's archives. Its `update-formula` workflow downloads the four it names (the two
`apple-darwin` and the two `linux-musl` archives), verifies each against the attestation `attest` made, and pins its
checksum; an archive with no attestation stops the bump, so `attest: true` in `release.yml` is what lets a release reach
Homebrew. The tap then installs and tests the formula from those archives on four platforms and lands the bump on its
`main`. It builds no bottle: the binaries are compiled once, by `release.yml`, and `brew install` downloads the archive.

After the homebrew-tap workflow lands the formula bump, it dispatches `finalize-release` back to this repo, which
idempotently flips `make_latest: true`. Its `warm-main` job then calls `brettdavies/.github`'s `warm-dispatch.yml`,
which dispatches `ci.yml` on `main` and fills `main`'s CI caches once the release is out
([`RELEASES-RATIONALE.md` § Why CI warms `dev` and `main`](./RELEASES-RATIONALE.md#why-ci-warms-dev-and-main-and-deletes-what-no-run-can-read)).

Each coded stop in the reusable is an error annotation titled with its code, which links the heading in
[`brettdavies/.github`'s README](https://github.com/brettdavies/.github/blob/main/README.md) that gives the recovery.
`release-tag-moved` means `main` moved past the tag before the dispatched run checked it out; the annotation gives the
dispatch onto the tag's own ref, which releases the tagged commit and saves no cache a later release restores.

The release links the caches `main`'s runs saved into the binaries it attests, so every workflow that runs on `main`
runs reviewed code only. Add no `pull_request_target`, `workflow_run`, or `issue_comment` workflow that checks out a
pull request's code or writes a cache under the release build's keys.

### When the dispatch job fails

A failed `Dispatch the release onto main` job built nothing. Its error annotation, titled `release-dispatch-failed`,
links here, and `scripts/release/postflight.sh release` fails on it. GitHub can accept a dispatch and still fail the job,
so look for the release run before you start one:

```bash
gh run list --workflow release.yml --branch main --event workflow_dispatch --limit 3
```

When no run titled `Release v<version>` is listed, dispatch it by hand:

```bash
gh workflow run release.yml --ref main -f tag=v<version>
```

→ Rationale (`make_latest` flow, musl hard-block, annotated-tag gotcha):
[`RELEASES-RATIONALE.md` § Release pipeline](./RELEASES-RATIONALE.md#release-pipeline).

### After publish: sync `dev` with the release

Once `finalize-release.yml` has flipped the GitHub Release to `published`, bring the release bookkeeping (`Cargo.toml`
version, `Cargo.lock`, `CHANGELOG.md`) and every other release-only edit back to `dev` so the integration branch starts
from the released baseline and `anc audit`'s embedded badge URL points at the released slug:

```bash
scripts/sync-dev-after-release.sh v0.2.0 --dry-run   # preview: creates no sync branch, returns to the starting branch
scripts/sync-dev-after-release.sh v0.2.0
```

The script writes the released version into `Cargo.toml`, refreshes the workspace entries in `Cargo.lock` from the
synced manifests with `cargo update --workspace --offline`, and copies `CHANGELOG.md` verbatim from `origin/main`. Every
other path `main` and `dev` disagree about, guarded paths excepted, is classified against the previous release tag and
`dev`'s own history. A path's copy is its content and file mode, or its absence:

- **dev-only**: `main` has the previous tag's copy, or one `dev` ever had. Listed and never adopted, with or without a
  flag: taking it would revert `dev`.
- **release-prep**: `main`'s copy is neither, and `dev`'s copy still matches the previous tag, so only the release
  changed it. Adopted.
- **contested**: `main`'s copy is neither, and `dev` changed it too. Listed and left out; `--include-contested` adopts
  every contested path.

So a change `dev` makes after the cut stays on `dev`, a revert or deletion included. A release-branch edit that restores
the previous tag's copy, or any copy `dev` had, however old, reads as dev-only too. Carry such an edit to `dev` in a `dev`
PR before the next cut, or that cut ships `dev`'s copy again.

`--only PATH` (repeatable) adopts exactly the release-prep or contested paths it names, and no other discovered path,
and lists the contested paths it does not name as withheld; a guarded, undiverged, dev-only, or misspelled path is
refused with exit 64. The version carriers and changelog are synced either way. Resolve anything left out by hand.
`--dry-run` fast-forwards the local `dev`, prints the dev-only and contested paths and the paths it would sync on
stdout, creates no sync branch, and returns to the branch it started on, as does any run that stops before its commit.
A checkout with no local `dev` gets one for the run, and a run that stops before its commit deletes it again. The script
reads `dev`'s history, so a shallow clone is refused with exit 65 (`git fetch --unshallow origin` deepens it). It exits
66 when the tag is not found or is not reachable from `origin/main`, 67 when the GitHub Release is missing, still a
draft, or not readable by `gh`, 68 when the sync branch already exists locally or on `origin`, and 78 when
`scripts/release/guarded-paths.sh` prints no pattern. Exit 1 means a command it ran failed.

The offline lock refresh needs every crate in the local registry cache. When the lock does not resolve, the script stops
with exit 70 before committing and leaves `dev` as it found it; run `cargo fetch` and re-run. Without `cargo` on `PATH`
it stops with exit 69. Guarded paths never enter discovery, so the sync cannot remove what lives only on `dev` by
design. After
committing, when the sync carried `CHANGELOG.md` and `git-cliff` is installed, the script runs
`scripts/generate-changelog.py --dry-run` and warns with the generator's own reason if the regenerated changelog would
differ (a PR body edited after the release, or a difference in line wrapping only). The warning does not block the
backport.

The script opens a PR against `dev`, its body listing each changed path under Modified, Created, or Deleted with why it
is in the sync; merge it once CI is green. The postflight backport gate looks for its
`chore(release): sync dev after <tag>` subject on `dev`. Never merge `main` into `dev` or push to `dev` directly: the
squash-merged histories share no recent ancestry, so the merge conflicts on every file both sides touched, and a direct
push bypasses `dev`'s required checks.

The backport is idempotent: re-running on a `dev` already in sync exits 0, leaves no branch or PR behind, and counts the
dev-only and contested paths that stay as `dev` has them.

After it merges, confirm the branches actually converged. This is what catches a contested path nobody resolved:

```bash
git fetch origin
# An empty pattern matches every path, so each check that reads GUARDED stops on its `:?` guard when it is empty.
GUARDED="$(scripts/release/guarded-paths.sh)"
: "${GUARDED:?scripts/release/guarded-paths.sh printed no pattern}" && git diff -z --name-only origin/dev origin/main \
  | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -Ev "$GUARDED" || echo "(converged)"
```

→ Rationale: [`RELEASES-RATIONALE.md` § Release pipeline](./RELEASES-RATIONALE.md#release-pipeline).

## Rollback

A bad release is rolled back at the registry and formula surfaces first, then repaired in git. Rollback re-points what
users get; it does not revert history. After rolling back, land a `fix/*` or `revert` through the normal `dev` to
`release/*` to `main` flow so `main` matches what is live. Knowing the last-good identifier before the release goes out
is a [`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md) gate.

The commands live under [Project specifics § Rollback commands](#rollback-commands).

→ Rationale: [`RELEASES-RATIONALE.md` § Rollback](./RELEASES-RATIONALE.md#rollback).

## Prose scrubbing

Three release-flow artifacts live outside any automated prose check and need a manual scrub before they ship:

- PR bodies (`gh pr create` / `gh pr edit` send body text directly to GitHub).
- `CHANGELOG.md` (a generated artifact built from upstream PR bodies).
- Release-PR bodies (composed after `CHANGELOG.md` has been generated).

This repository maintains its Vale configuration (`.vale.ini`), rule packs (`styles/`), and orchestrator
(`scripts/prose-check.sh`) on `dev`; `main` does not carry them. Point Vale at a `dev` checkout's `.vale.ini` via
`--config` (see the example below), after `vale sync` in that checkout has downloaded the packages `.vale.ini` lists.

```bash
# 1. Save the artifact to /tmp/.
gh pr view <num> --json body --jq .body > /tmp/body.md         # for PR body edits
# cp CHANGELOG.md /tmp/body.md                                 # for changelog scrub

# 2. Vale (against this repo's rule packs, from a dev checkout).
vale --no-global --config ~/dev/agentnative-cli/.vale.ini --output=line --minAlertLevel=error /tmp/body.md

# 3. LanguageTool grammar check via lt_check (~/dotfiles/config/shell/languagetool.sh).
#    Skips cleanly if LT is unreachable. Inspect: `lt_rules`, `lt_info`.
lt_check /tmp/body.md

# 4. unslop (em-dash density and AI-unique structural patterns).
~/.claude/skills/unslop/scripts/score.py /tmp/body.md

# 5. Apply fixes per finding. Re-run until 0 blocking and unslop score is 0.

# 6. Apply the cleaned version.
gh pr edit <num> --body-file /tmp/body.md     # for PR body edits
# ./scripts/generate-changelog.py             # for CHANGELOG.md (re-runs the PR-body fetch from GitHub)
```

For a `CHANGELOG.md` finding, fix the upstream PR body and regenerate. Hand-editing `CHANGELOG.md` directly produces
drift the next regeneration overwrites.

→ Rationale + which artifacts need this:
[`RELEASES-RATIONALE.md` § Prose scrubbing scope](./RELEASES-RATIONALE.md#prose-scrubbing-scope).

## Branch protection

Two rulesets are committed under `.github/rulesets/` and applied to the repo via the GitHub API:

- `protect-main.json` (required signatures, linear history, squash-only merges via PR, required status checks
  (`ci / Fmt, clippy`, `ci / Tests (1/1)`, `ci / Windows check`, `ci / Package check`,
  `ci / Security audit (advisories)`,
  `ci / Security audit (bans licenses sources)`, `ci / Shellcheck`, `ci / Changelog`,
  `guard-docs / check-forbidden-docs`, `guard-provenance / check-provenance`,
  `guard-release / check-release-branch-name`, `lint / actionlint`), creation/deletion blocked, non-fast-forward
  blocked).
- `protect-dev.json` (required signatures, deletion blocked, non-fast-forward blocked, required status checks
  (`ci / Fmt, clippy`, `ci / Tests (1/1)`, `ci / Windows check`, `ci / Package check`,
  `ci / Security audit (advisories)`,
  `ci / Security audit (bans licenses sources)`, `ci / Shellcheck`, `ci / Completions freshness`, `lint / actionlint`,
  `Web feature (clippy, test)`, `changelog-bump / Surface growth needs a minor section`)). PR-only norm is convention +
  `guard-release-branch` on the main side.

`dev` requires only the checks that report on every PR. `ci / Changelog`, the three guards, and `Release matrix check`
stay off its list: each runs on some PRs and not others, and a required check that never reports leaves a PR pending
forever. `dev` also does not require a branch to be up to date before it merges, so a merge does not re-run every open
PR behind it. The repository-admin bypass is what lets a planning document push to `dev` directly.

`ci / Security audit (advisories)` is required on both branches, and `ci.yml` passes `advisories_blocking: true` so the
run itself goes red. An advisory published against a dependency therefore blocks unrelated merges until the dependency
moves or the advisory is acknowledged in `deny.toml`.

### Applying changes

```bash
# First apply (creating a ruleset):
gh api -X POST repos/brettdavies/agentnative-cli/rulesets --input .github/rulesets/protect-dev.json

# Subsequent updates (replace by ID — find via `gh api repos/brettdavies/agentnative-cli/rulesets`):
gh api -X PUT repos/brettdavies/agentnative-cli/rulesets/<id> --input .github/rulesets/protect-main.json
```

→ Status-check context strings (inline vs reusable):
[`RELEASES-RATIONALE.md` § Status-check context strings](./RELEASES-RATIONALE.md#status-check-context-strings).

## Project specifics

Operational ship-channel details for `agentnative`: version carriers, secrets, channels, targets, bootstrap, rollback.
Not rationale, not pre-cut checks.

### Version carriers

`cut-release-branch.sh` leaves the version carriers alone and writes only `CHANGELOG.md`. On the staged branch, before
the commit, in this order:

```bash
# 1. Bump the crate to the version the cut was given, and refresh its lockfile entry.
sed -i 's/^version = ".*"/version = "0.2.0"/' Cargo.toml
cargo update -p agentnative

# 2. Regenerate the completions, which catches any subcommand or flag change missed
#    during dev.
./scripts/generate-completions.sh

# 3. Refresh the skill.json fixture (the host destinations) from upstream and review the diff.
bash scripts/sync-skill-fixture.sh && git diff src/skill_install/skill.json

# 4. Bump the bundled CA set. `anc web` verifies TLS against webpki-roots rather than
#    the host trust store, so a public site on a root issued after the last release
#    fails locally while passing on anc.dev — a parity break that reads as a target
#    defect. The run's evidence distinguishes a bundled-root rejection, but the fix is
#    a newer release, so the bundle moves every time.
cargo update -p webpki-roots && git diff Cargo.lock | rg webpki-roots

# 5. Merge the open web-audit bump PR to dev before cutting the branch, if there is
#    one. web-audit-bump.yml opens it whenever agentnative-site's dev head changes a
#    vendored input. This prints what a bump would take right now, without opening
#    anything:
bash scripts/web-audit-bump.sh --dry-run

# 6. Refresh the top-level domain list bare `anc <name>` routes against. A stale copy
#    fails safe, because a new domain stays offline and `anc web <name>` reaches it,
#    but a release is when a user would next see the new one route. Refresh Linguist's
#    extensions with it: read the diff for a new name that is also a top-level domain,
#    which stops routing unless `SITES_OUTNUMBER_FILES` lists it.
bash scripts/sync-tlds.sh && git diff --stat src/web_audit/tlds-alpha-by-domain.txt
bash scripts/sync-linguist-extensions.sh && git diff src/web_audit/linguist-extensions.txt
```

A difference from steps 2 through 6 is content `dev` did not carry; preflight's diff-B lists it for review, and the backport
brings it to `dev` after the release. `scripts/release/preflight.sh mechanics` checks the `Cargo.toml` version against
`anc --version` and the top section of `CHANGELOG.md`.

`scripts/release/preflight.sh smoke` runs `scripts/release/web-parity-gate.sh`, which refuses a release whose `anc web`
differs from anc.dev. `web-audit-release-gate.yml` runs the same script on PRs to `main`, not as a required check.
[Handling a bump PR](#handling-a-bump-pr) explains each refusal.

### Handling a bump PR

`web-audit-bump.yml` opens one PR, from `bot/web-audit-bump`, whenever agentnative-site's `dev` head changes a vendored
input or the pin is not on site `dev`. It updates that PR on later runs, and stands down once the branch carries port
commits, with or without an open PR, so push port work as new commits. Delete the branch to start over. A large bump
arrives as several commits, each marked `Web-Audit-Bump: part <n>`, because GitHub times out a single large signed
commit. What counts as the bot's own is a commit GitHub committed that carries the mark, or a merge GitHub committed, so
an amended commit or a merge pushed from a clone counts as port work. A conflict resolved in GitHub's web editor does
not, because a conflict there sits in paths the bump regenerates. A `dev` merge leaves an open PR alone when it already
carries the site's head and the merge touched only planning docs or nothing `scripts/cargo-inputs.sh` counts as a cargo
input, so its CI is not restarted for nothing.

Once the bot stands down it no longer edits the PR, so before merging a bump that carries port commits, retitle it and
refresh its body, because the squash commit records both:

```bash
gh pr edit bot/web-audit-bump --title "feat(web): re-pin to agentnative-site dev <sha> and port <what the port adds>"
gh pr view bot/web-audit-bump --json body --jq .body > body.md
# In body.md, rewrite the Divergences, Unported and Web suites sections and the Changelog for the port.
gh pr edit bot/web-audit-bump --body-file body.md
```

When the site reverts what an open bump carries, no later run updates that PR, because `dev`'s pin already matches the
site's head: close it. If it merges anyway, the next run moves the pin, and `web-audit-stale` holds a release until
then.

While the pin sits on a site PR whose paths site `dev` has never held, a run reports `nothing to bump` with a warning,
and `web-audit-pin` names the path, so the site PR lands first. A path `dev` held and then dropped fails the run.

**A green bump** moved the pin and reproduces the site, or records where it does not. Read its body's Divergences and
Unported sections: when both say None, `anc web` matches anc.dev at the new pin, and merging it is all the work there is.
A body that lists deleted vendored files needs a closer read, because a site change that removes scenarios shrinks the
parity evidence and no test can see that. A title ending in `(web suites fail, port needed)` means a failure neither the
ledger nor the unported list absorbs; the body names the tests, and the PR needs a port before it can merge.

When a bump changes a check, also re-run the comparison `docs/web-audit-skill-coverage.md` records.

**A ledger entry** is a corpus element the engine does not reproduce at the pin, in
`tests/fixtures/web-audit-divergences.toml`. It names the site PR that set the golden value the engine misses. Merging the
bump is safe, since the gate below holds the release. To close entries, port that site PR's behavior in its own PR: the
suites fail with `now matches the site; remove this entry` for each element the port fixes, and deleting those entries
is what makes them pass. Regenerate instead of editing by hand when many move:

```bash
WEB_AUDIT_SITE_REPO=<site checkout> scripts/web-audit-divergence-ledger.py --since <old pin>
```

**An unported entry** is a handler kind or eval rule this build cannot run. Its checks skip wherever they apply, so a
full `anc web` run there exits 3, reads `could not check`, and flags its score as not comparable with anc.dev. Where the
site's type or an antecedent rules a check out, the run keeps its verdict. Tests that pin a full run's verdict give up
only that verdict and name the checks in the bump PR. To close one, add the handler to
`src/web_audit/handlers/` and the kind or rule to `build_support/web_registry/vocab.rs`, then port what the ledger holds
for those checks. The binding, the skip, and the stand-downs all clear together.

The gate refuses a release with a stable code, what is wrong, and its fix:

| Code                 | Refuses when                                      | Fix                                                                        |
| -------------------- | ------------------------------------------------- | -------------------------------------------------------------------------- |
| `web-audit-ledger`   | The divergence ledger has entries                 | Port the site PRs the entries name and delete the entries they close       |
| `web-audit-unported` | A vendored check binds Unsupported                | Port the handler kind or eval rule the check names                         |
| `web-audit-pin`      | The vendored pin is not reachable from site `dev` | `gh workflow run web-audit-bump.yml --ref dev`, then merge the PR it opens |
| `web-audit-stale`    | Site `dev` moved a vendored input past the pin    | Merge the open bump PR, or run `web-audit-bump.yml` and merge its new PR   |
| `web-audit-gate`     | The tree has no `src/web_audit/`                  | Re-cut it with `scripts/release/cut-release-branch.sh <version>`           |
| `web-audit-gate`     | The gate died or printed nothing                  | Run `scripts/release/web-parity-gate.sh --bin <anc>` and read its error    |

A release waits on an open bump PR by design: the CLI does not ship behind site `dev`. The default build carries
`anc web`, so a release tree without `src/web_audit/` is broken, and the gate refuses it. The gate reads the binary
preflight takes from `BIN_PATH`, built with `cargo build --release`.

### Required secrets

| Secret                 | Purpose                                                                                                                                                                                  | Lifecycle                                      |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `CI_RELEASE_TOKEN`     | Fine-grained PAT, Contents R+W, Pull requests R+W. Used by `release.yml` to dispatch the Homebrew formula update, and by `web-audit-bump.yml` to land its signed commit and open its PR. | Rotated annually.                              |
| `CARGO_REGISTRY_TOKEN` | crates.io API token. Required only for the first publish.                                                                                                                                | Removed after Trusted Publishing was enforced. |

`GITHUB_TOKEN` is automatic; CI (`ci.yml`) needs `contents: read` and `pull-requests: read`, the latter for the
changelog check that reads a PR's files, and uses no extra secrets. The jobs that delete caches or start a run hold
`actions: write` on the job alone: `ci.yml`'s `prune-caches`, `pr-cache-cleanup.yml`, and `finalize-release.yml`'s
`warm-main`.

### Distribution channels

| Channel        | Identifier                              | Populated by                                            |
| -------------- | --------------------------------------- | ------------------------------------------------------- |
| crates.io      | `agentnative` (installs `anc`)          | `release.yml` `publish-crate` (OIDC Trusted Publishing) |
| Homebrew       | `brettdavies/tap/agentnative`           | `brettdavies/homebrew-tap` `update-formula` dispatch    |
| GitHub Release | `v<version>` assets + `sha256sum.txt`   | `release.yml` `release`, then `finalize-release.yml`    |
| cargo-binstall | resolves from the GitHub Release assets | `[package.metadata.binstall]` in `Cargo.toml`           |

### Cross-compile target matrix

Seven targets, listed in the `build` row of [§ Tagging and publishing](#tagging-and-publishing). The two musl rows are
hard-blocking (`linux_musl_required: true`) and the x86_64-musl binary is exec-verified inside `alpine:latest`
(`linux_musl_verify_alpine: true`). A release compiles the seven rows once, on the tag push. `release-matrix-check.yml`
builds the same rows on a PR to `dev` that changes `Cargo.toml`, `Cargo.lock`, or `rust-toolchain.toml`, since those
are the changes that break a cross-compiled row, so a broken row surfaces on the change that broke it. It does not run
for a release branch, a release PR, or the backport of a release's version bump; `gh workflow run
release-matrix-check.yml --ref release/v<version>` runs it on a release branch when a release wants a rehearsal.

Four of the archives are also what Homebrew installs. `Formula/agentnative.rb` in `brettdavies/homebrew-tap` names
`agentnative-aarch64-apple-darwin.tar.gz`, `agentnative-x86_64-apple-darwin.tar.gz`,
`agentnative-aarch64-unknown-linux-musl.tar.gz`, and `agentnative-x86_64-unknown-linux-musl.tar.gz`, and installs the
`anc` at the top of each archive's single directory. The musl builds are the Linux ones because they are static and run
against any glibc, Homebrew's included. An archive name, the place of `anc` inside it, and those four targets are
therefore a contract with the formula: change one and the tap's bump for the next release fails, so the formula changes
in the same step.

### First-time publish (one-time)

The initial crate publish requires a regular crates.io API token (Trusted Publishing needs the crate to exist first).
`agentnative` completed this step; its first crates.io version is `0.1.0-alpha.1`. The steps it ran:

1. Verify your email on crates.io (`https://crates.io/settings/profile`).
2. `cargo publish` locally with `CARGO_REGISTRY_TOKEN` set.
3. Configure Trusted Publishing on crates.io: `https://crates.io/settings/tokens/trusted-publishing` → add
   `brettdavies/agentnative-cli`, workflow `release.yml`.
4. Enable "Enforce Trusted Publishing" to block token-based publishes.
5. Remove the `CARGO_REGISTRY_TOKEN` repository secret.

Subsequent releases use the OIDC flow built into `release.yml`: no static token in CI.

### Rollback commands

Record the previous tag before pushing the new one; every command below needs it.

```bash
PREV=v0.1.0      # last-good tag
BAD=v0.2.0       # the release being rolled back

# crates.io: yank the bad version. Existing lockfiles keep resolving it; new resolutions
# (cargo install, cargo binstall, which follows the crates.io index) skip it.
cargo yank --version "${BAD#v}" agentnative

# GitHub Release: re-point /releases/latest at the last-good tag.
gh release edit "$PREV" --latest
gh release edit "$BAD" --prerelease

# Homebrew: revert the formula bump on the tap so `brew install` resolves the last-good version.
gh api repos/brettdavies/homebrew-tap/commits --jq '.[0:5][] | .sha[0:7] + " " + .commit.message'
# then revert the formula-bump commit via a PR to the tap's main. A release the tap published with a
# bottle (0.6.0 and earlier) also has an `agentnative: add <version> bottle.` commit to revert first.
```

Un-yank with `cargo yank --undo --version <version> agentnative` if the yank was wrong. A yanked crate version cannot be
re-published; the fix ships as the next patch version through the normal flow.

## Related docs

- [`RELEASES-PREFLIGHT.md`](./RELEASES-PREFLIGHT.md) (pre-cut go/no-go checklist gating release-branch creation)
- [`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md) (post-tag verification of the publish pipeline)
- [`RELEASES-RATIONALE.md`](./RELEASES-RATIONALE.md) (release flow rationale, CHANGELOG pipeline, branch-protection
  pitfalls)
- [`.github/pull_request_template.md`](.github/pull_request_template.md) (PR body structure with changelog sections)
- [`AGENTS.md`](AGENTS.md) (running `anc`, project structure, adding new audits)
- [`README.md`](README.md) (install channels, principles, CLI reference)
