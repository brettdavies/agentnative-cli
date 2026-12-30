# Security policy

## Report a vulnerability

Do not open a public issue. Use one of these instead:

- [GitHub's private reporting form](https://github.com/brettdavies/agentnative-cli/security/advisories/new), which only
  the maintainer can read
- Email to `security@anc.dev`

Say what is affected: the command and its arguments, the platform and the `anc --version` line, and the target it ran
against, or the file or workflow for a problem in the repository. Give the steps to reproduce the problem, and describe
what someone could do with it.

One person maintains this project, so there is no guaranteed response time.

## What this policy covers

- The `anc` binary and its subcommands: `audit`, `web`, `skill install`, `skill update`, `emit`, and `completions`
- The release artifacts: the seven archives and `sha256sum.txt` on GitHub Releases, their build-provenance attestations,
  the SBOM attestation for the archives, and the `agentnative` crate on crates.io
- The Homebrew formula `brettdavies/tap/agentnative`: the archives it installs, and the formula file, which lives in
  `brettdavies/homebrew-tap`. Report a problem in either through this repository's form.
- This repository's source, build, workflows, release scripts, and git hooks, including the files it vendors from other
  repositories

Report a vulnerability in `anc.dev` or in the skill package that `anc skill install` downloads to
[the site's repository](https://github.com/brettdavies/agentnative-site/security/advisories/new).

A wrong verdict, or an audit that graded a tool incorrectly, is a bug, not a vulnerability. The
[`false-positive`](https://github.com/brettdavies/agentnative-cli/issues/new?template=false-positive.yml) and
[`scoring-bug`](https://github.com/brettdavies/agentnative-cli/issues/new?template=scoring-bug.yml) issue forms take
those for a CLI tool. A wrong website-check verdict, from `anc web` or from anc.dev, goes to
[the site's issue forms](https://github.com/brettdavies/agentnative-site/issues/new/choose).

## Which versions get fixes

Releases are cut from `main`, and the repository has no maintenance branch. Fixes ship in the next release, and only the
latest release gets them, on GitHub Releases, crates.io, and Homebrew.

## Test on a local copy

Reproduce a problem against a local build where you can. [`CONTRIBUTING.md`](./CONTRIBUTING.md#dev-setup) has the setup.

Behavioral audits run the target binary, so audit only a tool you are willing to run. Point `anc web` only at a server
you run or a site you are allowed to test.
