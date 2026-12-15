# Vendored agent-native CLI spec

This directory is a **vendored copy** of the agent-native CLI spec, which lives in
[`brettdavies/agentnative-site`](https://github.com/brettdavies/agentnative-site/tree/main/src/data/spec) under
`src/data/spec/`, frozen at spec 0.8.0. Files here are not edited by hand; they are mirrored from the site's latest
release tag and consumed by `build.rs` to generate the `REQUIREMENTS` slice at build time. The currently vendored
version is recorded in [`VERSION`](./VERSION).

For the spec's landing page, with the leaderboard, badge convention, and acknowledgements, see
[anc.dev](https://anc.dev).

## Resync

Run from the repo root:

```sh
scripts/sync-spec.sh             # the site's latest release tag
scripts/sync-spec.sh --ref dev   # a named branch, tag, or commit SHA
```

The script resolves the ref with `gh api` against the repository `SPEC_REMOTE_URL` names
(`https://github.com/brettdavies/agentnative-site.git` by default) and fetches each file under `src/data/spec/` from the
GitHub contents endpoint at that ref into a temporary directory, copying them here once all have arrived. A ref GitHub
does not have, or one that carries no `src/data/spec/VERSION`, exits 1 without writing. When the API is unreachable or
`gh` is not authenticated, it falls back to a local site checkout (`$HOME/dev/agentnative-site` by default; override
with `SPEC_ROOT`) and reads files with `git show`, so the checkout's working tree is left as it is.
`scripts/sync-spec.sh --help` prints the full usage.

## Layout

| Path                       | Source under `src/data/spec/` | Purpose                                                              |
| -------------------------- | ----------------------------- | -------------------------------------------------------------------- |
| `VERSION`                  | `VERSION`                     | Spec version string; surfaced as `SPEC_VERSION`                      |
| `CHANGELOG.md`             | `CHANGELOG.md`                | Spec change history; informational                                   |
| `principles/p*.md`         | `principles/p*.md`            | Frontmatter parsed by `build.rs` → `REQUIREMENTS`                    |
| `principles/scoring.md`    | `principles/scoring.md`       | Scoring-formula authority; reference only (not parsed by `build.rs`) |
| `principles/flag-names.md` | `principles/flag-names.md`    | Flag-name reading rule; reference only (not parsed by `build.rs`)    |

The site's `src/data/spec/README.md` is not vendored. `principles/flag-names.md` holds the rule for reading a flag name
in requirement text, including how a requirement that names a double-dash flag applies to a help that declares only
single-dash names and when a single letter meets a requirement; the behavioral audits read `--help` by the same rule. A
ref that predates the file has none, and `scripts/sync-spec.sh` vendors the rest without it.

## Licensing

Upstream content is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). This crate is
dual-licensed MIT / Apache-2.0; vendoring a CC BY 4.0 source requires attribution only, satisfied by this README plus
the upstream project link in each principle's frontmatter `id` field.
