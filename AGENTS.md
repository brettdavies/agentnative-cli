---
name: agentnative
binary: anc
description: Agent-native CLI linter that audits whether a CLI follows the 8 agent-readiness principles. Bundle covers operator-facing usage, project structure, and the audit catalog.
homepage: https://anc.dev
repository: https://github.com/brettdavies/agentnative-cli
---

# AGENTS.md

## Running anc

The crate is `agentnative`. The installed binary is `anc`.

```bash
# Audit current project — `audit` is implicit when the first non-flag arg is a path; `web` is
# inserted instead when it reads as a network target and names no existing path
anc .

# Audit a website for agent readiness, from this machine
anc web localhost:8787

# Resolve a command on PATH and run behavioral audits against it
anc --command ripgrep

# JSON output for parsing
anc . --output json

# Quiet mode (warnings and failures only)
anc . -q

# Filter by principle (1-7)
anc . --principle 4

# Behavioral audits only (no source analysis)
anc . --binary

# Grade one of several built binaries (a directory that builds several exits 2 without it)
anc . --bin xr

# Source audits only (no binary execution)
anc . --source

# Suppress inapplicable MUSTs for a categorical exception
anc . --audit-profile human-tui

# Install the companion skill bundle into your host's skills dir
anc skill install claude_code             # ~/.claude/skills/agent-native-cli
anc skill install --dry-run codex         # read the package record, print the install command, write nothing
anc skill install factory --output json   # emit envelope on success and error
```

Bare `anc` (no arguments) prints help and exits 2. This is a non-negotiable fork-bomb guard: when agentnative dogfoods
itself, children spawned without arguments must not recurse into `audit .`. Bare `anc skill` likewise prints help and
exits 2.

## Skill install

`anc skill install <host>` downloads the hosted skill package from `https://anc.dev/skill.json` into a host's canonical
skills directory, and `anc skill update <host>` replaces an install with the current package. Both need `curl` on
`PATH`. Six hosts ship: `claude_code`, `codex`, `cursor`, `factory`, `kiro`, `opencode`. `--help` enumerates them; the
JSON envelope's `host` field reports the chosen one verbatim. `--all` installs or updates every host from one download.

Output envelope (`--output json`) is uniform across success and error and across `--dry-run` and live install:

```json
{
  "action": "skill-install",
  "host": "claude_code",
  "mode": "dry-run",
  "command": "anc skill install claude_code",
  "destination": "<resolved-dest>",
  "destination_status": "absent",
  "status": "success",
  "would_succeed": true,
  "url": "https://anc.dev/.well-known/agent-skills/agent-native-cli/<version>.tar.gz",
  "digest": "sha256:<64 hex digits>",
  "version": "<version>"
}
```

Field-presence rules: `would_succeed` only on `mode: "dry-run"`; `url`, `digest`, and `version` once the record was read
and accepted; `exit_code` is `curl`'s exit status on `record-unreadable` and `download-failed`, `1` (the status `anc`
exits with) on `write-failed`, `0` on a live success, and absent on every other reason; `reason` only when
`status: "error"`, with one of the typed values below; `path` only on `write-failed`, the path the write was creating or
moving, or on a dry run the directory the write would be in; `message` and `next_step` on every error and never on a
success.
`destination_status` is one of `absent` / `empty-dir` / `non-empty-dir` / `file`, and is what the destination holds
when the command runs. `file` is anything there but a directory, a link to a missing target included, and fails with
`destination-is-file` before any download. An `update` over an installed package reads `non-empty-dir`, and one that
creates the install reads `absent`, so an agent tells a replacement from a fresh install.

A dry run writes nothing. `would_succeed` covers the record, what the destination holds, and whether `anc` may write in
the directories the install writes in, judged by the kernel's permission check on unix and on Windows only by whether
each is a directory. It does not cover free space or quota. A dry run that finds a directory the install cannot write in
reports `write-failed` with the live run's `message`, which names the directory to make writable. Its `path` is the
directory the write would be in, which is the directory to create when that one is missing.

In text mode an error is one `error: <reason>: <path>` line, naming the path to change on `write-failed` and the
destination on any other reason. It goes to stdout, except on a dry run, which prints a failure on stderr and nothing on
stdout, so `eval $(anc skill install --dry-run <host>)` runs nothing.

`next_step` is `{action, command, docs}`. `command` is `anc skill <verb> <host>` for the host that failed, with
`--dry-run` kept on a dry run, so running it does nothing the caller did not already ask for. It carries no `--output`
and no `--all`, so add `--output json` to read the envelope again. `action` says when to run it: `retry` (a later run
can clear it), `fix-environment` (change what `message` names on this machine first), or `report-issue` (nothing on this
machine fixes it; `docs` is the site repo's issue tracker).

| `reason`                                       | Retry?                                                                                                               | `next_step.action`                                                           | Next command                                                                                                                                                                                                                                                                                            |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `destination-not-empty`, `destination-is-file` | No                                                                                                                   | `fix-environment`                                                            | `anc skill update <host>` when the path is a skill install, which loses local edits there; for a symlink, another directory, or a file, move the path away                                                                                                                                              |
| `home-not-set`                                 | No                                                                                                                   | `fix-environment`                                                            | Set `HOME`, then run the same command                                                                                                                                                                                                                                                                   |
| `curl-not-found`                               | No                                                                                                                   | `fix-environment`                                                            | Install `curl`, then run the same command                                                                                                                                                                                                                                                               |
| `record-unreadable`, `download-failed`         | When `exit_code` is 5, 6, 7, 18, 28, 52, 55, 56, or 92 (DNS, connect, timeout, a transfer cut short), and on 22 once | `retry` on those codes, `report-issue` on 47, `fix-environment` on any other | The same command; on 22 (an HTTP error), once after a few minutes, then report it on the site repo's issues; on 47 (a refused redirect), report it there at once; on any other code (TLS, a local write), curl's stderr line names it, and the manual install on `https://anc.dev/skill` needs no `anc` |
| `record-invalid`                               | No                                                                                                                   | `report-issue`                                                               | Upgrade `anc`, or install by hand from `https://anc.dev/skill`; unset a debug build's `ANC_SKILL_RECORD_URL`; report a record the site serves wrong on the site repo's issues                                                                                                                           |
| `digest-mismatch`, `package-invalid`           | No                                                                                                                   | `report-issue`                                                               | Report it on the site repo's issues (a download longer than the record's `size` is a `digest-mismatch`)                                                                                                                                                                                                 |
| `write-failed`                                 | No                                                                                                                   | `fix-environment`                                                            | Make the directory `message` names the write `in` writable, or free space on it, then run the same command; when an update could not move the old install back, `path` is where it is: move it back to the destination first                                                                            |

Exit codes follow the P4 convention: `0` for success, `1` for any envelope error (typed `reason` set), `2` for clap
usage errors (unknown host, missing positional, bare `anc skill`) and for an I/O error that is not a write beside the
destination, such as reading the destination, which prints an `app-error` JSON envelope on stderr under `--output json`
and an `error:` line in text mode, which under `--all` names the host after `error:`. That envelope's `next_step` is
`fix-environment`, with the same `command` as above.
It carries `host`, the host that failed, and, when the error names one, `path`, the path it could not read, so under
`--all` an agent can tell which host's destination failed. Its `message` ends with what to do.
Under `--all`, neither a `write-failed` host nor an `app-error` host stops the remaining hosts, and the run exits with
the highest code any host produced. A panic, a bug in anc, ends the run at `3` with a `panic` envelope on stderr, never
stdout, whose `next_step.action` is `report-bug`.

The download runs `curl` through `Command::args`, with no shell and no `env_clear`, restricted to `https` (or `http` to
a loopback URL) with no redirect followed, and bounded in size and time. The record names the archive; the install reads
only `name`, `version`, and `source.{type,url,digest,size}`, accepts an archive URL only on the record's own origin, and
takes destinations from the compiled host map, never from the record. The archive's length and SHA-256 must match the
record, and every entry must be a regular file at a plain relative path before any byte reaches the destination. The
package is staged beside the destination and renamed in, so a failed install or update leaves the destination as it was.
`CLAUDE.md` § Skill Install Verb lists every rule.

`ANC_SKILL_RECORD_URL` replaces the record URL in a debug build only (an `https://` URL, or a loopback `http://` one
whose archive shares its origin); a release build never reads it.

The host map (`SkillHost` enum, `KNOWN_HOSTS`, `resolve_host`, `host_envelope_str`) is **build-time-generated** from the
`destinations` of `src/skill_install/skill.json` by `build.rs::emit_skill_hosts`. To add or change a host, edit the JSON
(or run `bash scripts/sync-skill-fixture.sh` to pull the upstream site contract) and `cargo build` regenerates the Rust
map; no hand edits to `src/skill_install.rs` are required. CI's `skill-fixture-drift.yml` runs `--check` on every PR to
catch fixture vs upstream drift.

## Agent-facing JSON surface

`anc audit <target> --output json` emits a scorecard whose `schema_version` names its shape, and `anc emit schema`
prints the JSON Schema (draft 2020-12) that describes it. The schema is at `0.x` while `anc` is pre-launch: shape may
evolve before first public release, when it locks at `1.0`. During `0.x`, additive fields are the norm; consumers should
feature-detect new keys rather than pinning to an exact value. The current shape includes the following scorecard-level
fields beyond the base `results` / `summary`:

- `audience`: `"agent-optimized"` / `"mixed"` / `"human-primary"` / `null`. Derived from 4 signal behavioral audits
  (`p1-non-interactive`, `p2-json-output`, `p7-quiet`, `p6-no-color-behavioral`). Informational only; never gates totals
  or exit codes.
- `audience_reason`: present only when `audience` is `null`. Values: `"suppressed"` (signal audit masked by
  `--audit-profile`) or `"insufficient_signal"` (signal audit never produced). Tells an agent *why* there's no label.
- `audit_profile`: echoes the applied `--audit-profile <category>` flag value. `null` when no profile is set.
- `coverage_summary.{must,should,may}.verified`: requirements verified by an audit that actually ran. Audits suppressed
  by `--audit-profile` do not count as verified; suppression means verification was intentionally skipped.
- `spec_version`: the `agentnative-spec` version this CLI was built against. Sourced at build time from
  `src/principles/spec/VERSION` by `build.rs`; reads `"unknown"` if that file was missing at build time. Pin against
  this to know which spec contract the scorecard's requirement IDs reference.
- `tool`: `{ name, binary, version }`. Identifies what was scored. `version` is best-effort (manifest field for project
  mode; for binary/command mode, `<bin> --version`, then each short alias the help declares as a version flag); `null`
  when probing fails or is declined by the self-spawn guard. Schema `0.4` addition.
- `anc`: `{ version, commit }`. Identifies the `anc` build that produced the scorecard. `commit` is `null` for builds
  outside a Git checkout. Informational, not signed provenance. Schema `0.4` addition.
- `run`: `{ invocation, started_at, duration_ms, platform: { os, arch } }`. `invocation` reflects what the user typed
  (captured pre-injection). `started_at` is RFC 3339 UTC. Schema `0.4` addition.
- `target`: `{ kind, path, command }`. `kind` is `"project"` / `"binary"` / `"command"`. The unused field is always
  `null`, never missing. Schema `0.4` addition.
- `badge`: `{ eligible, score_pct, embed_markdown, scorecard_url, badge_url, convention_url }`. Agent-native badge
  derivation from the live run. `score_pct` is the credit-weighted score defined in `agentnative-spec`
  `principles/scoring.md`, over behavioral-layer rows only: `round(100 × Σ w·credit / Σ w)`, with credit 1 for `pass`,
  0.5 for `warn`, and 0 for `fail` and `opt_out`; `n_a`, `skip`, and `error` are excluded. `eligible` is true iff
  `score_pct >= 70` (`BADGE_ELIGIBILITY_FLOOR_PCT`) and a tool slug was derivable. `embed_markdown` is `null` below the
  floor (do-not-nag contract). `scorecard_url` / `badge_url` are populated whenever a slug exists, even below the floor;
  `convention_url` always points at `https://anc.dev/badge`. Schema `0.5` addition. The text-mode hint (`--output text`)
  prints the same embed snippet only when eligible; below-floor runs print nothing badge-related.

`--audit-profile` accepts exactly 4 values: `human-tui`, `file-traversal`, `posix-utility`, `diagnostic-only`. Unknown
values exit 2 with a structured error. The full per-category mapping of suppressed audit IDs is committed to
`coverage/matrix.json` under the `audit_profiles` section. Agents should read that file rather than scraping `--help`:

```bash
jaq '.audit_profiles' coverage/matrix.json
```

Suppressed audits appear in `results[]` as `status: "skip"` with evidence starting with
`"suppressed by audit_profile: "` (the shared prefix is pinned in `src/principles/registry.rs` as
`SUPPRESSION_EVIDENCE_PREFIX`).

## Exit Codes

- `0`: clean: no audit warned or failed
- `1`: warnings present, no failures
- `2`: failures, or usage errors (bare `anc`, unknown flag, mutually exclusive flags, an `anc audit` path that does not
  exist (`path-not-found`), a command not found on PATH (`command-not-found`), a file that is not executable
  (`path-not-executable`), a directory that builds several binaries with no `--bin` (`binary-ambiguous`), a `--bin` that
  names none of them (`unknown-bin`), `--bin` beside a binary target (`bin-needs-directory`))
- `3`: could not check: an audit errored, or none applied. An errored audit outranks a failure. A panic in anc exits 3
  too, with a `panic` error, or as one audit's or check's `error` row when the run could finish. For `anc web`, a target
  it cannot read (`invalid-target`), one that is not https (`insecure-scheme`), one that does not answer
  (`target-unreachable`), one whose certificate chain this run does not trust (`untrusted-certificate`), and one that
  presents a certificate anc web rejects (`invalid-certificate`). A bare `anc missing.dev` reads as a network target, so
  it reaches the network and exits 3 rather than 2.

Exit 2 is overloaded. To distinguish "ran but found problems" from "called incorrectly", parse stderr; usage errors
include `Usage:` text, and audit failures don't. Under `--output json`, every error is one envelope on stderr with a
`next_step` whose `action` is `show-help`, `choose-bin`, `rerun`, or `fix-target`, or, for `anc web`, also `retry`,
`list-checks`, or `add-ca-cert`, or, for an `app-error` at one `anc skill` host, `fix-environment`, or, for a panic on
any verb, `report-bug`; README § "Errors under `--output json`" has the contract.

## Project Structure

- `src/audit.rs`: Audit trait definition
- `src/audits/behavioral/`: audits that run the compiled binary
- `src/audits/source/rust/`: ast-grep source analysis audits
- `src/audits/project/`: file and manifest inspection audits
- `src/runner.rs`: binary execution with timeout and caching
- `src/project/`: project discovery: workspace declarations (`workspace/`), the gitignore-aware tree scan (`scan.rs`),
  the package inventory (`inventory.rs`), declared bins on disk (`bins.rs`) in cargo's target directory
  (`cargo_target.rs`), binary selection (`select.rs`), and the per-language source cache (`mod.rs`)
- `src/scorecard.rs`: output formatting (text and JSON)
- `src/types.rs`: AuditResult, AuditStatus, AuditGroup, AuditLayer
- `src/principles/registry.rs`: single source of truth linking spec requirements (P1–P8 MUSTs/SHOULDs/MAYs) to the
  audits that verify them
- `src/principles/matrix.rs`: coverage-matrix generator + drift detector

## Adding a New Audit

1. Create a file in the appropriate `src/audits/` subdirectory
2. Implement the `Audit` trait: `id()`, `group()`, `layer()`, `applicable()`, `run()`, and `covers()` if the audit
   verifies requirements in `src/principles/registry.rs` (return a `&'static [&'static str]` of requirement IDs)
3. Register in the layer's `mod.rs` (e.g., `all_rust_audits()`)
4. Add inline `#[cfg(test)]` tests
5. Regenerate the coverage matrix: `cargo run -- emit coverage-matrix` (produces `docs/coverage-matrix.md` +
   `coverage/matrix.json`, both tracked in git)

See `CLAUDE.md` §"Principle Registry" and §"`covers()` Declaration" for the registry conventions and drift-detector
behavior.

## Voice and prose rules

User-facing prose follows the **linter channel** rules in [`PRODUCT.md`](PRODUCT.md). Short version: second-person
imperative, no RFC 2119 keywords in error messages, no marketing voice, errors name "what failed / why / what to do."
`BRAND.md` and `PRODUCT.md` are the authoritative voice contract. The Vale rule pack this repository maintains in
`styles/` encodes the literal phrases for enforcement on contributor PRs against `dev`; the pack and
`scripts/prose-check.sh` are dev-only tooling and do not ship to `main`.

## Testing

```bash
cargo test                    # unit + integration tests
cargo test -- --ignored       # fixture tests (slower)
```

### Test fixtures

Rust crates under `tests/fixtures/*/` (e.g. `broken-rust/`, `perfect-rust/`, `source-only/`, `cfg-test-edge-cases/`) are
standalone fake projects the audits run against. They are intentionally **not** workspace members — making them members
would cause `cargo build` from the root to compile every fixture and would apply workspace-level lints, dependencies,
and profile overrides to them, changing what the audits see and defeating the purpose of the fixture.

Because there is no workspace, Cargo's `field.workspace = true` inheritance is unavailable. The edition on every fixture
`Cargo.toml` must be set explicitly and **must match the main crate's edition** (see the top-level `Cargo.toml`,
currently `edition = "2024"`). When the main crate bumps its edition (e.g. Rust 2027), bump every fixture in lockstep in
the same PR — a fixture lagging behind main is a silent skew that can mask audit regressions on edition-specific syntax.

The audits themselves parse fixture sources via tree-sitter and do not invoke `cargo build`, so the edition has no
effect on current audit behavior. The lockstep rule exists for the future case where an audit reads edition-specific
constructs, and for the general "the project tests against the edition the project ships with" principle.

## Spec source (principles)

The canonical specification of the 7 agent-readiness principles lives in
[`brettdavies/agentnative`](https://github.com/brettdavies/agentnative), one file per principle under `principles/`. A
snapshot is **vendored** into this crate at `src/principles/spec/`, and `build.rs` parses its frontmatter at build time
to generate the `REQUIREMENTS` slice: IDs in the spec frontmatter are the contract this CLI audits against. There is no
manual sync of requirement IDs; only the `Audit::covers()` declarations are hand-maintained.

The `anc` audits in `src/audits/` themselves are derived **manually** from each principle's prose. When a principle's
spec adds, removes, or reworks a requirement, propagate to the relevant audit(s) deliberately.

**Resync cadence:** rerun `scripts/sync-spec.sh` after every new `agentnative-spec` tag. The script queries the remote
for the latest `v*` tag automatically and falls back to a local checkout (`$HOME/dev/agentnative-spec` by default) if
the remote is unreachable. The resync is manual.

For iteration workflow, pressure-test protocol, and per-file structure of the spec itself, see
[`agentnative:principles/AGENTS.md`](https://github.com/brettdavies/agentnative/blob/main/principles/AGENTS.md). Read
before proposing a new audit that stretches the existing `P<n>` coverage.

When an audit is added or revised, its code or doc comment should name the principle code (`P<n>`) it implements for
traceability. Do not embed the principle text in the audit source.

## External signal / research

Curated external signal that informs principle iteration, audit rules, and positioning lives in the sibling research
folder:

- `~/obsidian-vault/Projects/brettdavies-agentnative/research/index.md`: top of the research tree. Lists every extract
  with date, topic, and which principles it maps to. Read this before adding new audits driven by external patterns or
  competitor behavior.
- `extracts/`: curated, topic-scoped files (verbatim quotes, principle mapping, recommended uses).
- `raw/`: full-text captures.

When an extract names concrete linter-rule candidates, walk its **"Linter rule coverage audit"** or equivalent section
against existing audits in `src/audits/` before opening a new audit.

## Documented Solutions

`docs/solutions/` (symlink to `~/dev/solutions-docs/`) is a searchable archive of documented solutions to past problems
(bugs, best practices, workflow patterns), organized by category with YAML frontmatter (`module`, `tags`,
`problem_type`). Search with `qmd query "<topic>" --collection solutions`. Relevant when implementing or debugging in
documented areas.
