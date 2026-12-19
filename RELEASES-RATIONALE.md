<!-- Canonical version: 2026.12.19 (generic) -->
# Releases rationale

Companion to [`RELEASES.md`](./RELEASES.md). RELEASES.md is the runbook (commands, paths, decision tables). This file
holds the WHY behind those rules: branching model, PR conventions, release pipeline, CHANGELOG generation, prose-check
pipeline, spec-vendor pipeline, branch-protection pitfalls.

Read this when:

- A rule in RELEASES.md doesn't make sense and you're tempted to change it.
- A new contributor asks "why do we do X this way".
- You're adding a new release-flow rule and need to know where it fits the existing model.

## Branching model

### Forever `dev`, ephemeral release branches

`dev` is never deleted, even after a release. The next release cycle reuses the same `dev`. The repo's
`deleteBranchOnMerge: true` setting doesn't touch `dev` as long as `dev` is never the head of a PR. Using a short-lived
`release/*` head is what keeps the setting compatible with a forever integration branch.

The guarded paths (`docs/plans/` and `docs/solutions/` among them; `scripts/release/guarded-paths.sh` prints the whole
set) live on `dev` only. They never reach `main`. `guard-main-docs.yml` blocks them from PRs targeting `main`, and
`guard-release-branch.yml` rejects any PR to main whose head isn't `release/*`.

### Why the release branch is cut from `main`, never from `dev`

Every release squash-merges into `main`, so `dev` and `main` diverge in history even as their content converges: after
the first release they share only an ancient merge-base. Cutting the release branch from `dev` (or merging `dev` into
`main`) forces a 3-way merge across that divergence: `add/add` collisions on files both sides changed, plus
rename/delete pairs git cannot auto-resolve. The conflict pile is an artifact of the lineage, not of the content
shipping.

Always cut the release branch from `origin/main` and bring `dev`'s content onto it as a forward diff, never by
reconciling histories. The default is the whole-tree overlay (`dev`'s tree asserted onto the base with
`git read-tree -u --reset`, then the guarded set stripped): `main` ships `dev`'s tree minus a small, known exclusion
set, so asserting that end-state directly is simpler and safer than hand-resolving a merge. The overlay commit carries
no per-PR history, so the changelog is built from the PRs merged into `dev` since the previous release
(`generate-changelog.py --from-dev-prs`) rather than from the branch's commits; the result is the same per-PR section a
cherry-picked branch would yield. Cherry-picking the dev squash-commits is kept only as an exception for a repo with a
stated reason it cannot overlay, at the cost of guarded-path conflict handling.

Either way, the release must start from a `main` that `dev` fully contains. Security PRs, hotfixes, and config edits
land on `main` first, and both constructions take `dev`'s content for the files they touch, so anything `main` holds
that `dev` never received is reverted by the release. `scripts/release/drift.sh` lists that set and the cut waits until
it is empty.

### Why a script builds the release branch

The overlay and its checks are where a hand-typed command goes wrong quietly. `git checkout origin/dev -- .` writes
`dev`'s paths but leaves every file `main` carries and `dev` deleted, so those have to be read off a diff and removed,
and that diff and the added-docs listing both need `--no-renames`: with rename detection on, a deleted file pairs with
any similar addition, reports as `R`, and drops out of a filter on `D` or `A`. `scripts/release/cut-release-branch.sh`
asserts the tree with `git read-tree -u --reset`, which carries the deletions with no diff to read, and runs its checks
as code the `github-repo-setup` bats suite covers. The version bumps stay with the operator: which files carry a version
is project-specific, and a workspace member's next version is a judgment read from the PRs' changelog blocks, not an
input the script can take.

### Version branch naming

Branch naming `release/v<version>` or `release/v<version>-<slug>` (e.g. `release/v0.1.0`,
`release/v0.2.0-python-checks`) makes release branches sortable and unambiguous when multiple cuts are in flight. The
`v<version>` prefix is required: `scripts/generate-changelog.py` extracts the version from the branch name. Slug is
kebab-case, short, descriptive.

## PR body conventions

### No explainer prose in the body

Every section of a PR body is user-facing substance only: the **net diff**, what is changing for the consumer that was
not already there, not the commit history or intermediate state that produced it. Workflow mechanics (cherry-pick,
regenerate, pre-push gate, CI behavior) are documented in RELEASES.md and `.github/`, NOT in the PR body. Triple-diff
output, leak-check narration, patch-id cherry-check counts, pre-push gate results, CI check status, exclusion rationale,
and other verification artifacts stay local; anomalies get fixed before push, not audit-trailed in the body.

The PR body is read by humans reviewing what shipped. Workflow mechanics and tool-fix provenance are noise from that
perspective; they belong in this file, the script outputs, and the commit history respectively.

### Why `feat`/`fix` are preferred over `chore`

`cliff.toml` drops commits whose subject starts with `chore`, `style`, `test`, `ci`, or `build`, unless the subject
carries `!` or the body carries `BREAKING CHANGE:`, which go to the Breaking group first. Mistyping a user-facing change
as `chore` silently strips it from release notes. Prefer `feat` / `fix` when the change has any user-observable effect
(config defaults, env vars, default behaviors, new commands, output format changes).

Security advisory bumps in particular use `fix(deps):`, never `chore(deps):`, so they appear in the changelog. A bumped
dependency that closes a CVE is user-visible value, not internal tooling.

### Why required-when-empty sub-headers

`Related Issues/Stories` has four labels (`Story:` / `Issue:` / `Architecture:` / `Related PRs:`). `Files Modified` has
four sub-headers (`Modified` / `Created` / `Renamed` / `Deleted`). All four must appear in every PR, even when empty:
write `- None.` or `n/a` rather than deleting the label. Reason: scanners and humans both rely on a known section shape.
Conditionally-absent sections force every reader to mentally check "did the author skip this or does it not apply?"

### Why no AI attribution

`Co-Authored-By: Claude ...`, robot emoji / "Generated with Claude Code" trailers, or any similar AI-attribution trailer
is banned from commit messages and PR bodies. Commits and PRs stand on their own technical content. Attribution trailers
are noise and they age poorly as tools shift.

### Why no hard line wraps

Author each paragraph and each bullet as one logical line, however long. GitHub soft-wraps for display. Hard wraps
within prose produce visible mid-sentence breaks in some renderers and interfere with the prose-check pipeline: Vale's
line-anchored output reports findings against split lines, and LanguageTool's input handling can choke on certain
control-char interactions.

### Why release-PR bodies repeat changelog entries from upstream PRs

The release PR carries the same changelog bullets as the feature PRs it ships. The repetition is intentional and
harmless: the release PR merges into `main`, so `--from-dev-prs`, which reads `dev`'s history, never sees it, and
`cliff.toml` skips the `release:` squash commit on the git-cliff path, so it is never counted twice.

### Why internal-tooling commits don't appear in `## Changelog`

`chore(cliff): ...`, `chore(prose-check): ...`, and similar internal-tooling commits don't appear in the PR body's
`## Changelog`. They are not user-facing. They belong in commit history and in the Files Modified section of the PR
body, not in the source-of-truth release notes.

## Triple-diff verification

`cut-release-branch.sh` screens the staged release tree twice before the commit (A: release→dev for paths outside the
guarded set and the version carriers, B: no guarded path added or modified in release→main) and enumerates what the
release adds (D). The cherry-pick exception runs three diffs (A: main→release, B: release→dev for paths outside the
guarded set, C: dev→main) plus a patch-id cherry check. This is belt-and-suspenders because missed cherry-picks have
shipped to `main` on sibling repos before, and the file-level diff in B alone doesn't catch the patch-id false-negative
class.

B excludes only the guarded set, not all of `docs/`: a directory under `docs/` that ships to `main` would otherwise hide
a missed change there.

### Why the guarded set resolves from the workflow

`guard-main-docs` is what CI enforces on a PR to `main`: the reusable workflow's hardcoded base list plus this repo's
`extra_paths` (`styles/`, `.vale.ini`, `scripts/prose-check.sh`). Every hand-kept copy of that union (runbook,
checklist, preflight script) drifted from it, and a copy that omits a guarded path reports a real leak as clean while CI
turns red after the push. `scripts/release/guarded-paths.sh` reads `extra_paths` out of the caller workflow and adds the
base list, so registering a path in the workflow is the only edit a new guarded path needs. The base list is the one
copy that still needs a manual edit when the reusable changes, because it lives in another repo. Entries are globs with
one rule set shared by the reusable and the script (`**/` any depth, `*` and `?` within a segment, trailing slash guards
the subtree), so `**/.agent/` guards that directory wherever it appears and the two never disagree about what is
guarded.

### Why the release enumerates what it adds

The leak check screens the diff against the registered set, so it says nothing about a category nobody registered. A new
engineering directory or a stray note under `docs/` passes the local check and `guard-main-docs` alike. Check D lists
every `docs/` file and every markdown file the release adds to `main` outside the guarded set and puts them in front of
a human; each one needs a reason to ship, or it gets registered in `extra_paths` and dropped from the branch. Root-level
markdown is in scope because an agent-facing glossary at the repo root is exactly the kind of addition a `docs/`-only
listing misses.

### Why patch-id cherry-check output is noisy

In a squash-merge workflow, `git cherry HEAD origin/dev` produces many `+` lines that need human triage. They do NOT
auto-block the release. Expected sources of false positives:

1. **Historical commits squash-merged in prior releases.** The squash commit on main has a different patch-id than the
   dev commits it consolidates, so old commits show as `+` forever. Anything older than the previous release tag is
   almost always this.
2. **Cherry-picks where conflict resolution stripped guarded paths** (`docs/plans/`, `docs/brainstorms/`, etc.) or
   otherwise altered the tree. Same source-code intent, different patch-id.
3. **Intentionally skipped commits** (docs-only commits, release-prep backports, revert-and-redo prep steps).

A real miss looks like: a recent feat/fix/chore commit on dev whose *file content* is not yet on main. To triage a `+`
line:

```bash
git show <sha> --stat                       # what did it touch?
git diff origin/main..HEAD -- <those-files> # already on release?
```

If every touched file is guarded OR the content is already on main via a prior squash, it's a false positive (no
action). Otherwise cherry-pick the commit and re-run the triple-diff.

## CHANGELOG generation

### Generated, never hand-written

`scripts/generate-changelog.py` (vendored from the `github-repo-setup` skill, with the repo-local `cliff.toml`) is the
only sanctioned way to update `CHANGELOG.md`. On an overlay-built release branch it runs as `--from-dev-prs`: the PRs
merged into `dev` since the previous release are the entries, and each PR's body supplies its `## Changelog` subsections
under the six headings of [`RELEASES.md` § Versioning](./RELEASES.md#versioning) (`Breaking changes`, `Added`,
`Changed`, `Deprecated`, `Fixed`, `Documentation`), with author and PR-link attribution. A heading outside the six still
renders, after them. On a cherry-picked branch it runs `git-cliff` first to prepend a versioned entry from the branch's
commits, then expands the same way.

If a PR's body offers no changelog section at all, its title becomes a bullet under the group `cliff.toml` gives the
same commit (`type!:` under Breaking changes, `feat` under Added, `fix` under Fixed, `docs` under Documentation,
anything else under Changed), except for `chore`, `ci`, `build`, `style`, and `test` PRs, which stay out unless they
carry a `## Changelog` of their own, and the `release:` PR, which is bookkeeping. A body that carries the `## Changelog`
heading and leaves it empty is the PR template's way of saying the PR ships nothing user-facing, and the fallback
respects that whatever the title: internal work also lands as `fix(ci)`, `fix(hooks)`, or `fix(release)`, which the skip
list does not cover. `preflight.sh changelog-sections` names every PR whose entry would fall back to its title. To fix a
wrong CHANGELOG entry, fix the input: edit the squash-merged PR body, then re-run the script. Do **not** edit
`CHANGELOG.md` directly.

On a PR to `main`, the `ci / Changelog` required check fails when a published crate's manifest changed and the changelog
beside it did not (a member that keeps none is held to the root's); `publish = false` crates are exempt.
`preflight.sh mechanics` checks that the release changelog opens on the release version with no `[Unreleased]`
placeholder. The release workflow cuts the GitHub Release body from the section whose heading names the tag's version,
and falls back to generated notes, with a warning, when there is none.

### Why the changelog sections set the version

A SemVer release's bump comes from the headings its PRs filed, not from commit markers or a judgment made at the cut:
the author of a change knows best whether it adds, fixes, or breaks a contract surface, and the heading records that
answer where review sees it. `generate-changelog.py --bump` reads the same sections the release notes are built from, so
the version and the notes cannot disagree. A `!:` commit stays a cross-check: a PR can break the contract with no
marker, and a marker can sit on a change outside the contract. The rules, the pre-1.0 shift, the MSRV rule, and the
small-break exception are in [`RELEASES.md` § Versioning](./RELEASES.md#versioning).

### Why `cliff.toml` skips chore/style/test/ci/build

These commit types do not produce user-facing content, so neither generation path emits a bullet for one on the strength
of its subject alone. What differs is the handling when such a PR *does* carry `## Changelog` content, and the two paths
differ in a way that decides how much the title matters:

- **`--from-dev-prs`.** The generator enumerates merged PRs and reads each body directly. A body with `## Changelog`
  content is extracted whatever the title says, so a `test:` or `chore:` PR carrying real bullets still lands in the
  section. The skip list applies only to the no-body fallback, where the title would otherwise become a bullet on its
  own.
- **`git-cliff` (the cherry-pick path).** The commit parsers drop these types from the skeleton before any PR body is
  fetched, so the PR number never enters the section, the expansion pass never reaches it, and its bullets are silently
  lost.

So on a cherry-picked branch a mistyped subject loses content: cross-check the generated section against `gh pr view
<num> --json body`, correct the title (e.g. `chore` → `feat`), re-amend the cherry-pick subject, and re-run. On a
`--from-dev-prs` branch the title costs only the fallback bullet, so the check worth making there is narrower: a PR with
an *empty* `## Changelog` and a skipped type that nonetheless shipped something user-facing. Either way the fix is to
the input, never to `CHANGELOG.md`.

## Release pipeline

### Annotated tags + Trusted Publishing

Always use annotated tags (`-a -m`). Bare `git tag <name>` silently fails with `fatal: no tag message?` on machines
where `tag.gpgsign=true` is set globally (a brettdavies dotfile default). See
[solutions: git tag fails with tag.gpgsign, use annotated tags](https://github.com/brettdavies/solutions-docs/blob/main/best-practices/git-tag-fails-with-tag-gpgsign-use-annotated-tags-2026-04-13.md).

For Rust CLI repos, subsequent releases use the OIDC Trusted Publishing flow built into `release.yml`: no static token
in CI. The initial publish requires a regular crates.io API token because Trusted Publishing needs the crate to exist
first; that token is removed after the bootstrap publish.

### Why `make_latest: false` then `finalize-release`

The GitHub Release is created visible-but-not-latest (`make_latest: false`): visible, so `cargo-binstall` and the
release's asset URLs resolve while the tap works; not latest, so `/releases/latest` does not point at a version Homebrew
cannot install yet. The tap verifies the archives, tests the formula bump on four platforms, and lands it; it builds no
bottle, so nothing is uploaded back to this repo's release. It then dispatches `finalize-release` back to this repo,
which idempotently flips `make_latest: true`. End result: crate on crates.io, GitHub Release marked latest, Homebrew
formula updated, all atomically advertised.

### Why CI warms `dev` and `main`, and deletes what no run can read

A pull request restores caches from its own `refs/pull/<n>/merge` scope, its base branch, and the default branch, and
only a run outside a pull request can write a branch's scope. CI's checks run on pull requests, so without a warm run
every new pull request builds its dependencies cold and saves a full set of its own: 9 entries, 1.43 GiB, for a pull
request into `dev`. GitHub keeps 10 GB of caches per repository and evicts the least recently read first, and a closed
pull request's entries count against that until they go unread for seven days.

- A push to `dev` runs `ci.yml` as a warm run: each job builds what its check compiles with execution off and saves its
  cache, and the `warm` caller job reports as `warm / <job>`, never under a required `ci / <job>` name. The prune job
  then deletes the `dev` caches that a manifest or lockfile change left behind.
- The release merge starts no CI run, so the release has the account's runners to itself. `finalize-release.yml`'s
  `warm-main` job dispatches the warm run on `main` once the release is marked latest. That set serves stacked pull
  requests, whose base branch holds no caches, and that run's prune drops `main`'s caches for the previous lockfile.
- `pr-cache-cleanup.yml` deletes a pull request's caches when it closes, since no later run can read them.

A pull request that moves a cache key (a `Cargo.lock` change, any `Cargo.toml` field but a version, or the toolchain
pin) still saves its own set and holds it until it closes. The prune does not group across a toolchain change, so the
previous toolchain's set stays until it goes unread for seven days. CI's Linux jobs keep one entry each rather than
sharing one: `ci.yml` defines only two of its own, which build the dev and release profiles, and the reusable workflow's
jobs keep an entry each whatever the caller passes.

### Why backport `main` → `dev` after publish

Once `finalize-release.yml` has flipped the GitHub Release to `published`, the release-bookkeeping files on `main`
(`Cargo.toml` version, `Cargo.lock`, `CHANGELOG.md`) need to reach `dev` so future builds from `dev` report the released
version (and so `anc audit`'s embedded badge URL points at the right slug, not a stale one) and so the next dev work
starts from the released baseline.

The backport is a PR opened by `scripts/sync-dev-after-release.sh`, never a merge of `main` into `dev` and never a
direct push. The squash-merged branches share no recent history, so a merge conflicts on every file both sides touched,
and a direct push to `dev` bypasses its required status checks. The script writes the released version into `Cargo.toml`
with an in-place line edit (other `Cargo.toml` lines on `dev`, such as post-release deps or a `rust-version` bump, are
preserved), refreshes the workspace entries in `Cargo.lock` from the synced manifests rather than copying `main`'s lock
(which would revert dependency updates `dev` merged after the release), copies `CHANGELOG.md` verbatim from
`origin/main`, and opens the PR; the postflight backport gate treats that merged PR as the durable signal that the
backport ran.

Other release-only edits are discovered rather than listed. A release branch is edited for reasons nobody predicts (a
doc fix, a reverted payload, a deleted config), each such edit is made against `main`'s base, and a fixed list misses it
silently; the next release's overlay then restores `dev`'s copy over `main`'s and undoes the edit. Discovery is bounded
by the previous release tag, the last point the two branches agreed: a path where `main` has the tag's copy, or one
`dev` ever had, is dev-only and never adopted. Of the rest, a path whose `dev` copy still matches that tag is
release-prep and adopted, and a path `dev` changed too is contested, reported, and adopted only when the operator names
it (`--only PATH`) or takes every contested path (`--include-contested`), so widening the copy cannot revert `dev`'s
unreleased work.

Asking whether `dev` ever had `main`'s copy tells what the cut carried apart from what the release branch edited,
without knowing which `dev` commit the release was cut from, which nothing records. It cannot tell apart an edit that
puts a path back to the tag's copy or to any copy `dev` had, however old, such as a reverted payload. That reads as
dev-only and reaches `dev` only through a `dev` PR, because overwriting `dev` by mistake costs more than carrying one
edit back by hand.

The backport is idempotent: re-running on a `dev` already in sync exits 0 without creating a branch or PR.

### Rollback

Rollback happens at the surface users consume (crates.io, the GitHub Release, the Homebrew formula), not in git. Yanking
a crate version, re-pointing `releases/latest`, and reverting the formula bump are fast and reversible; rewriting `main`
is neither, and the release flow exists so that `main` only ever moves forward through a PR. After the rollback, the fix
or revert lands through `dev`, a release branch, and `main` like any other change, so the branch reconverges with what
is live. Recording the last-good identifier before the release is what makes the rollback a single command under
incident pressure.

### Why two musl rows are hard-blocking

The cross-compile matrix builds 7 targets; the two musl rows (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`)
are statically linked. `linux_musl_required: true` in the reusable workflow input makes their failures hard-block the
release, and `linux_musl_verify_alpine: true` runs the x86_64-musl binary inside `alpine:latest` after build as an
exec-compat sanity check. Alpine and other musl-libc hosts can run them without glibc, so a green musl row matters: the
dynamic targets fail loudly on missing-symbol mismatch, but a statically-linked binary that happens to compile could
still segfault on first exec without the verify step.

The musl archives are also what the Homebrew formula installs on Linux. A soft-failed musl row would publish a release
with no archive for the tap to pin, so the formula bump for that release would stop.

### Known CI transient: cargo-deny Docker Hub timeout

The `EmbarkStudios/cargo-deny-action` container image is pulled from Docker Hub at job start. Docker Hub timeouts
periodically cause this step to fail before any real work runs. Recovery: `gh run rerun <id> --failed`. Don't treat the
first red as a real advisory failure until the second attempt also fails.

## Spec-vendor pipeline

The `agentnative-cli` repo vendors the spec from `agentnative-site`'s `src/data/spec/` via `scripts/sync-spec.sh`, which
reads the site's latest release tag by default, and `build.rs` generates the principle registry from the vendored files.
No CI workflow checks the vendored copy. The release checklist does: `RELEASES-PREFLIGHT.md` asks that a sync with no
arguments leaves no diff, so a tag never ships a vendored spec that differs from the one anc.dev serves, and the
scorecard's `spec_version` names the spec its requirement IDs come from.

The skill-fixture refresh (`scripts/sync-skill-fixture.sh`) is the analogous pipeline for skill metadata: the Rust map
(`SkillHost` / `KNOWN_HOSTS` / `resolve_host`) regenerates from the JSON automatically on the next `cargo build`. No
manual src edits needed.

## Prose scrubbing scope

Three release-flow artifacts live outside any automated prose check and need a manual scrub before they ship:

- **PR bodies.** `gh pr create` and `gh pr edit` send body text directly to GitHub; no automated prose check has reach
  there.
- **`CHANGELOG.md`.** A generated artifact built from upstream PR bodies; it inherits whatever prose those PR bodies
  carry, so scrubbing happens at generation time on the release branch.
- **Release-PR bodies.** The `release/v<version>` PR to `main` carries contributor-authored wrap-up text composed after
  `CHANGELOG.md` has been generated, and the same out-of-repo gap applies.

This repository maintains its Vale configuration, rule packs, and orchestrator on `dev`, and `guard-main-docs` keeps
them off `main`, so the scrub points Vale at a `dev` checkout's `.vale.ini` via `--config`.

Scrub-before-submit (author in `/tmp/`, scrub there, submit via `--body-file`) avoids the round-trip of "submit, scrub,
edit, scrub again". Every fix lands locally and the public PR sees only clean text. The auto-format hook skips `/tmp/`
paths so the body keeps its authored shape and no soft-wrapping is injected.

For a `CHANGELOG.md` finding, fix the upstream PR body (which `generate-changelog.py` re-fetches every run) and
regenerate. Hand-editing `CHANGELOG.md` directly produces drift the next regeneration overwrites.

## Branch protection

### Status-check context strings

The `required_status_checks[].context` strings in `protect-main.json` and `protect-dev.json` MUST match exactly what
GitHub publishes for each check:

- **Inline job** (with `name:` field): published as just `<job-name>` (no workflow-name prefix).
- **Reusable-workflow caller** (`uses: .../foo.yml@ref`): published as `<caller-job-id> / <reusable-job-id-or-name>`.

Mixing these produces a stuck-but-green PR: all actual checks report green, but the ruleset waits forever on a context
that will never appear. Confirm the real contexts after a first CI run with:

```bash
gh api repos/brettdavies/agentnative-cli/commits/<sha>/check-runs --jq '.check_runs[].name'
```

### Why rulesets live in-repo

Committing the JSON alongside code means ruleset changes land via the same review process as workflow changes. A
`chore(ci): tighten protect-main` change goes through dev → release/* → main like anything else.

## Related docs

- [`RELEASES.md`](./RELEASES.md) (operational runbook: commands, paths, decision tables)
- [`RELEASES-PREFLIGHT.md`](./RELEASES-PREFLIGHT.md) (pre-cut checklist gating the release-branch cut)
- [`RELEASES-POSTFLIGHT.md`](./RELEASES-POSTFLIGHT.md) (post-tag verification of the publish pipeline)
- [`AGENTS.md`](AGENTS.md) (running `anc`, project structure, adding new audits)
- [`README.md`](README.md) (install channels, principles, CLI reference)
- [`.github/pull_request_template.md`](.github/pull_request_template.md) (PR body structure with changelog sections)
