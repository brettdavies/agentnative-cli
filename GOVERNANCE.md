# Governance

## Who decides

[Brett Davies](https://github.com/brettdavies) is the only maintainer of `agentnative-cli`. The maintainer decides what
the project takes on, which changes merge, and when each release ships.

## How a change is made

1. A bug report or a proposal starts as an issue. [`CONTRIBUTING.md`](./CONTRIBUTING.md#contribution-tiers) says which
   form to use, and which changes need an agreed design before any code.
2. Code arrives as a pull request against `dev`, where the automated checks must pass.
3. A release moves `dev` to `main`, and the tag publishes to GitHub Releases, crates.io, and Homebrew.
   [`RELEASES.md`](./RELEASES.md) has the procedure.

## Checks, scores, and the spec

Audits grade every tool against the same requirements. A tool can declare settings that shape its own verdicts in a
`.anc.toml` file, such as `domain_verbs`, `confirm_flags`, and `not_destructive`. Whoever runs `anc` can pass
`--audit-profile`, which suppresses the audits that do not apply to a class of tool. The scorecard shows each one on the
rows it shaped. [`README.md`](./README.md#configuration-anctoml) describes the `.anc.toml` settings.

A disputed verdict on a CLI tool is settled by whether the audit applied the requirement correctly. The
[`false-positive`](https://github.com/brettdavies/agentnative-cli/issues/new?template=false-positive.yml) and
[`scoring-bug`](https://github.com/brettdavies/agentnative-cli/issues/new?template=scoring-bug.yml) issue forms take
those reports. A disputed website-check verdict goes to
[the site's issue forms](https://github.com/brettdavies/agentnative-site/issues/new/choose).

The badge score follows the spec's `principles/scoring.md`, vendored in [`src/principles/spec/`](./src/principles/spec).
The spec is frozen at 0.8.0 and takes no principle-level changes.

## Security reports

[`SECURITY.md`](./SECURITY.md) says how to report a vulnerability in private.

## New maintainers

There is no process for adding maintainers.
