# Contributing to `agentnative-cli`

`anc` is the reference linter for the
[agent-native CLI spec](https://github.com/brettdavies/agentnative-site/tree/main/src/data/spec). This repo holds the
Rust source, the scoring engine, the language auditors, and the registry. For visitor-facing cross-repo navigation, see
[`anc.dev/contribute`](https://anc.dev/contribute).

## Contribution tiers

`anc` accepts three shapes of contribution. All three are welcome; none is required. CLI work skews toward Tier 3
because the linter is the implementation surface. Most improvements are concrete code.

| Tier            | Shape                                                                                                                                                                                                                                                                     | Intake                                                                                                                                                                                                                                                                                                                        | Effort   |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| **1. Signal**   | False-positive report, scoring bug, feature request, install or platform issue, registry omission                                                                                                                                                                         | [`false-positive`](https://github.com/brettdavies/agentnative-cli/issues/new?template=false-positive.yml) / [`scoring-bug`](https://github.com/brettdavies/agentnative-cli/issues/new?template=scoring-bug.yml) / [`feature-request`](https://github.com/brettdavies/agentnative-cli/issues/new?template=feature-request.yml) | ~5 min   |
| **2. Proposal** | A new language auditor design, a scoring-engine rework, a new audience or audit profile, a registry expansion                                                                                                                                                             | Issue with the design before opening a PR; maintainer agreement is the gate                                                                                                                                                                                                                                                   | ~1-2 hrs |
| **3. Code**     | Language auditor implementations, false-positive fixes, scoring-engine improvements, registry submissions ([`add-tool-to-registry`](https://github.com/brettdavies/agentnative-cli/issues/new?template=add-tool-to-registry.yml) template), platform / install-path fixes | PR against `dev` (per branch discipline)                                                                                                                                                                                                                                                                                      | Variable |

The spec is frozen at 0.8.0 and takes no principle-level changes (MUST/SHOULD/MAY tier changes, new principles,
applicability clauses), so no repo has an intake for them.

**Response expectations:** Tier 1 and Tier 2 are welcome and get a substantive reply when time allows. Tier 3 PRs are
reviewed when scope and time permit. A solo maintainer cannot promise merge windows; real PRs land.

## Branch model

```text
feat/* → PR to dev (squash merge)
       → overlay dev's tree onto release/v<X.Y.Z>, cut from main, minus the guarded paths
       → PR release/* to main (squash merge)
       → tag v<X.Y.Z> + GitHub Release + crates.io + Homebrew tap
```

`dev` is the integration branch. `main` is what consumers install. Engineering docs (`docs/plans/`, `docs/solutions/`,
`docs/brainstorms/`, `docs/reviews/`) live on `dev` only and are blocked from `main` by `guard-main-docs.yml`. Full
procedure in [`RELEASES.md`](./RELEASES.md).

## Dev setup

```bash
git clone https://github.com/brettdavies/agentnative-cli && cd agentnative-cli
cargo build                   # builds the `anc` binary
cargo test                    # unit + integration tests
cargo deny check              # supply-chain audit (licenses, advisories)
git config core.hooksPath scripts/hooks   # activate the hooks (next section)
```

The `anc` binary lives at `target/debug/anc` after build; `cargo run -- audit .` against any CLI's source tree runs the
full scoring pipeline locally. For the registry source of truth (the list of tools rendered on `anc.dev/scorecards`),
see [`src/principles/registry.rs`](src/principles/registry.rs).

## Pre-push hook battery

The repo ships a hook pair. The pre-push hook mirrors CI: `cargo fmt --check`, `cargo clippy -Dwarnings`, `cargo test`
and `cargo doc` for the default build and for `--no-default-features`, an MSRV check, `cargo-deny check`, shellcheck,
shfmt, actionlint, and the Windows compatibility checks. CI runs the default build's tests under cargo-nextest, with the
`ci` profile in `.config/nextest.toml`, where the hook runs `cargo test`. The hook reports every failing step in one
run, and skips the cargo steps when `scripts/cargo-inputs.sh`, the classifier CI uses, finds no cargo input among the
pushed files. `scripts/cargo-inputs.paths` lists the inputs no string literal in the Rust sources names. The pre-commit
hook runs the fast checks on the staged files only. A check whose tool is not installed is skipped with a note naming
the install command. Activate the hooks once after clone:

```bash
git config core.hooksPath scripts/hooks
```

PRs that pass the hook locally also pass CI. Fix locally before pushing; the hook is the gate.

## Pull requests

- **Title format:** [Conventional Commits](https://www.conventionalcommits.org/) (`type(scope): description`). The PR
  title becomes the squash-merge commit subject and lands in `CHANGELOG.md` via `cliff.toml` at release time, so write
  it as the commit message you want in history.
- **Body:** follow [`.github/pull_request_template.md`](.github/pull_request_template.md). The `## Changelog` section is
  the source of truth for `CHANGELOG.md` entries. Write for users, not implementers. Never hand-edit `CHANGELOG.md`.
- **Scope:** keep PRs small and single-purpose where possible. False-positive fixes and new language auditors each
  warrant their own PR.
- **Tests:** new auditors ship with a unit test and a regression fixture; scoring-engine changes ship with before/after
  scorecards for at least three tools from the registry.
- **Full-corpus before/after:** before a scoring-engine change merges, a maintainer scores the whole registry with the
  base and head builds in one pinned scorer image and attaches the row diff to the PR. The harness lives in
  `agentnative-site`: `bash docker/score/compare.sh diff --cli ~/dev/agentnative-cli --image <image-id> --noise
  <noise.tsv> <base-ref> <head-ref>`. Its
  [README](https://github.com/brettdavies/agentnative-site/blob/dev/docker/score/README.md#comparing-two-anc-builds)
  covers the A/A run that produces the noise list and how to read the report.

## Registry submissions

Adding a tool to the leaderboard ([`anc.dev/scorecards`](https://anc.dev/scorecards)) goes through this repo's
[`add-tool-to-registry`](https://github.com/brettdavies/agentnative-cli/issues/new?template=add-tool-to-registry.yml)
template, which proposes the tool. After triage, the entry lands via a PR against
[`src/principles/registry.rs`](src/principles/registry.rs) and the scoring pipeline generates the scorecard. A direct PR
is also welcome.

A scorecard that graded a tool wrong takes a different path: file it with this repo's
[`scoring-bug`](https://github.com/brettdavies/agentnative-cli/issues/new?template=scoring-bug.yml) template, not as a
registry submission.

## AI disclosure

All contributions require a one-sentence AI disclosure stating what was AI-written and what was human-written. This
applies to:

- Issue submissions (required field in all templates)
- Pull requests
- Follow-up comments on issues and PRs (if AI-assisted, add disclosure at the end)

**Examples:**

- "Entirely human-written."
- "Evidence gathered by hand; proposed wording drafted with Claude and edited."
- "Bug reproduction is human-observed; analysis section was AI-assisted."

## Security

Do not file security issues in the public tracker. Use the
[GitHub private security advisories channel](https://github.com/brettdavies/agentnative-cli/security/advisories/new).

## License

Dual-licensed: MIT or Apache-2.0 at the consumer's option. No CLA. The Apache-2.0 side carries the standard contributor
patent grant under §3 of the license. See [`LICENSE-MIT`](./LICENSE-MIT) and [`LICENSE-APACHE`](./LICENSE-APACHE).

## Cross-repo navigation

The full visitor-facing menu lives at [`anc.dev/contribute`](https://anc.dev/contribute). Per-repo intakes:

- [Spec](https://github.com/brettdavies/agentnative-site/tree/main/src/data/spec): principle text, frozen at 0.8.0, in
  the site repo
- This repo: the linter, the scoring engine, the registry
- [Site](https://github.com/brettdavies/agentnative-site): anc.dev source, leaderboard renderer, live-scoring
- [Skill package](https://anc.dev/skill): agent-facing package, install paths; its source lives in the site repo
