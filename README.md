# agentnative

[![agent-native](https://anc.dev/badge/anc.svg)](https://anc.dev/score/anc)
[![Crates.io](https://img.shields.io/crates/v/agentnative.svg)](https://crates.io/crates/agentnative)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-blue.svg)](#license)

Audits whether your CLI follows the 8 agent-readiness principles, and whether your website is readable by the agents
that come looking. `anc audit` scores a command-line tool; `anc web` scores an HTTP(S) target against the same check
registry [anc.dev](https://anc.dev) runs, from your own machine, so a localhost, private or internal site the hosted
auditor cannot reach is auditable where it runs.

`anc` dogfoods the spec it enforces. The badge above is its own live score.

## Install

The crate is published as `agentnative`. The binary is called `anc`.

```bash
# Homebrew (installs anc)
brew install brettdavies/tap/agentnative

# From crates.io
cargo install agentnative

# Pre-built binary via cargo-binstall
cargo binstall agentnative

# Pre-built binaries from GitHub Releases
# https://github.com/brettdavies/agentnative-cli/releases
```

The Homebrew formula installs the pre-built archive the release publishes for your platform, checked against the
checksum the formula pins, and compiles nothing. The tap pins a checksum only after it has verified the archive against
the release's build-provenance attestation;
[Verifying an archive](https://github.com/brettdavies/homebrew-tap#verifying-an-archive) in the tap's README has the
command that repeats the check.

`cargo install agentnative --no-default-features` leaves out `anc web` and its networking stack: `anc --help` lists no
`web` subcommand, the `anc emit web-*` readers are absent, and a network-shaped argument routes to `anc audit` like any
other. The stack needs a C compiler, as the rest of the build does, plus `clang-cl` on Windows on Arm and NASM on 32-bit
x86 Windows, so `--no-default-features` is also the way past a build failure there.

Each release archive carries a build-provenance attestation and an attested SBOM, signed by the release workflow. To
check that an archive you downloaded was built by it, from this repository:

```bash
gh attestation verify agentnative-x86_64-unknown-linux-gnu.tar.gz --repo brettdavies/agentnative-cli \
  --signer-workflow brettdavies/.github/.github/workflows/rust-release.yml
```

Releases up to 0.6.0 carry no attestation; compare those against the release's `sha256sum.txt`.

## Install the skill

`anc` installs a companion skill package, published at [anc.dev/skill](https://anc.dev/skill), that teaches AI coding
agents how to operate the linter and where to apply the principles. The install downloads the package, checks its length
and SHA-256 against the record at `https://anc.dev/skill.json`, and writes it only when every check passes. It needs
`curl` on `PATH`. Install it with one command per host:

```bash
anc skill install claude_code   # ~/.claude/skills/agent-native-cli
anc skill install codex         # ~/.codex/skills/agent-native-cli
anc skill install cursor        # ~/.cursor/skills/agent-native-cli
anc skill install factory       # ~/.factory/skills/agent-native-cli   (Factory Droid)
anc skill install kiro          # ~/.kiro/skills/agent-native-cli      (Kiro)
anc skill install opencode      # ~/.config/opencode/skills/agent-native-cli
```

`anc skill update <host>` replaces an install with the current package, so local edits in the install directory are
lost. `anc skill install --all` and `anc skill update --all` cover every host from one download.

Inspect the command before running it. A dry run reads the record, checks that the install could write where it goes,
prints the command, and writes nothing. On Windows the check covers only that each directory is one, and on every
platform it leaves out free space and quota. A dry run that fails prints its error on stderr and nothing on stdout:

```bash
anc skill install --dry-run claude_code
# anc skill install claude_code
```

JSON output (modes `dry-run` and `install`, success and error) shares one envelope shape. Agents parse the same fields
on every outcome. On a dry run, `would_succeed` says whether the install would go through, and a directory the install
could not write in is `write-failed`, with a `message` that names the directory to make writable:

```bash
anc skill install --dry-run claude_code --output json
```

If the site adds a host before this `anc` release knows about it, or `curl` is not available, follow the manual
installation steps on [anc.dev/skill](https://anc.dev/skill), which verify the download before unpacking it.

The destinations are compiled into this binary; new hosts ship in the `anc` release after the site publishes them. An
install failure names a `reason` (`curl-not-found`, `record-unreadable`, `record-invalid`, `download-failed`,
`digest-mismatch`, `package-invalid`, `write-failed`, or a destination reason), and `AGENTS.md` § Skill install gives
each one's retry answer. `write-failed` is a write that failed while the package was staged beside the destination,
the directory it goes in included, or swapped in, and its envelope names the `path` it was writing, or on a dry run
the directory the write would be in. Every error envelope carries a `message` and a `next_step` whose `command` is
`anc skill <verb> <host>` for the host that failed, without `--output` or `--all`;
[Errors under `--output json`](#errors-under---output-json) lists the actions.

## Quick Start

```bash
# Audit the current project (`audit` is the default subcommand)
anc .

# Audit a specific binary
anc ./target/release/mycli

# Resolve a command on PATH and run behavioral audits against it
anc --command rg

# Run only behavioral audits (skip source analysis)
anc . --binary

# Grade one of several binaries the repository builds
anc . --bin mycli

# Run only source audits (skip the compiled binary)
anc . --source

# JSON output for CI
anc . --output json

# Print the scorecard JSON Schema (draft 2020-12)
anc emit schema

# Filter by principle
anc . --principle 3

# Quiet mode (warnings and failures only)
anc . -q

# Audit a website from this machine (`web` is inserted for a network target)
anc localhost:8787
anc web https://anc.dev
```

## Configuration (`.anc.toml`)

`.anc.toml` declares a CLI's own vocabulary so audits stop counting it against the CLI:

```toml
[p2]
json_probe = ["version", "--client", "-o", "json"]
schema_command = ["explain"]

[p5]
confirm_flags = ["--noconfirm"]
not_destructive = ["clean"]

[p6]
domain_verbs = ["post", "like", "repost", "timeline"]
```

| Setting                | Audit                   | What it declares                                                           |
| ---------------------- | ----------------------- | -------------------------------------------------------------------------- |
| `[p2] json_probe`      | `p2-must-output-flag`   | A read-only call that prints JSON, for anc to run and check                |
| `[p2] schema_command`  | `p2-must-schema-print`  | The subcommand that prints the output schema, when it is not `schema`      |
| `[p5] confirm_flags`   | `p5-must-force-yes`     | Flags that confirm a destructive subcommand, beside the built-in names     |
| `[p5] not_destructive` | `p5-must-force-yes`     | Subcommands whose names read as destructive but are not                    |
| `[p6] domain_verbs`    | `p6-may-standard-names` | Verbs added to the standard list that subcommand names are checked against |

### The settings

`json_probe`: `p2-must-output-flag` accepts `--output`, a `--format` or `--output-format` whose definition names `json`,
and the `--json` and `--jsonl` aliases the spec names, when an option definition in the help declares one. It checks
the flag by passing `json` to it (an alias goes alone), spelled as
the help prints it, beside `--help` and `--version`, the only calls `anc` makes unprompted. A `--json` that takes a
value, such as a field list, is not the alias. Most tools answer those calls in text, and then the row is `skip`: `anc`
could not check, so the row is not scored. A declared probe is the call `anc` runs instead, exactly as written: no
shell, with the timeout, closed stdin, and `NO_COLOR=1` of every other probe. The row passes when the call exits 0 and
its stdout parses as JSON, and fails otherwise, with evidence naming the call and the file:
`` `kubectl version --client -o json` printed JSON; probe declared via .anc.toml [p2].json_probe ``. Declare a call that
only reads and exits on its own; `kubectl version -o json` contacts a cluster and exits 1 without one, while
`version --client` stays local. A probe that prints JSON also shows `p2-must-schema-print` that the tool emits
structured output when its help does not say so. The probe never stands in for the flag: when no option definition in
the help declares one of those flags, the row stays `opt_out`. The nearest file that declares `json_probe` supplies it,
and an empty list declares nothing.

`schema_command`: `p2-must-schema-print` looks for a `schema` subcommand or a `--schema` flag, at the top level and one
level down. A tool whose schema surface has another name, such as kubectl's `explain`, declares the subcommand path, one
token per level (`["emit", "schema"]` for `<bin> emit schema`). The declared path counts when each token is listed in
its parent's `--help`; `anc` reads a parent's help with `--help` and never runs the command itself. The row then passes,
and its evidence names the command and the file:
`` `kubectl explain` is the schema command declared via .anc.toml [p2].schema_command ``. A declared path the help does
not list leaves the row failing, and the evidence says so. A built-in `schema` surface takes priority. Entries are
lowercase. The nearest file that declares `schema_command` supplies it, and an empty list declares nothing.

`confirm_flags`: `p5-must-force-yes` requires each destructive subcommand's own `--help` to list a confirmation flag.
The built-in names are `--force`, `--yes`, `-y`, and `-f`. `--auto-approve`, `--assume-yes`, and `--confirm` count when
the subcommand's help line says the flag confirms without a prompt. A declared flag counts beside them under the same
test: the subcommand's `--help` lists it and its help line says it confirms without a prompt, so a declaration names the
flag and cannot stand in for one. A listed flag whose help line says anything else is not applied, and a failing row
says so: `` In `destroy`, `--nuke` in .anc.toml [p5].confirm_flags was not applied: its help does not describe
confirming without a prompt. `` Built-in and declared names match whole: `-f` does not match `-force-copy`. In a help
that declares no double-dash name, a single-dash name matches its double-dash spelling, so terraform's `-auto-approve`
meets the built-in `--auto-approve` without a declaration, and a declared `--noconfirm` meets a listed `-noconfirm`. An
entry written without dashes is read as a flag: `noconfirm` is `--noconfirm`, and `y` is `-y`. A pass that needed a
declared flag says so in the row's evidence, naming the subcommand, the flag, and the file:
`destroy accepts --noconfirm via .anc.toml [p5].confirm_flags`.

`not_destructive`: P5 defines a destructive operation by its effect: it deletes or overwrites data the tool cannot
regenerate, or modifies many records at once. `p5-must-force-yes` can only read a name, so it treats a subcommand as
destructive by its name (`delete`, `rm`, `purge`, `clean`, and names built on them). A tool whose `clean` clears
regenerable caches, for one, declares it here, and the audit applies that as the author's claim and leaves it out of the
destructive set. A false declaration is the author's published statement. Entries are lowercase; they are compared with
the lowercased subcommand name. The row's evidence names each subcommand left out and the file that declared it,
`declared not destructive: clean via .anc.toml [p5].not_destructive`, and its `waivers` field lists them as
`{subcommand, file}`. Text mode prints that evidence under the row, on a pass as well. When every destructive subcommand
is declared, the row is `skip`, as for a tool with none. A declared subcommand still counts as a write for
`p5-must-read-write-distinction`, because clearing a cache changes state.

An entry that is not lowercase, or that names no subcommand the help lists, is not applied, and the row's evidence says
so: `` `Clean` in .anc.toml [p5].not_destructive was not applied: entries are lowercase, so write `clean` `` or
`` `rmdir` in .anc.toml [p5].not_destructive was not applied: the help lists no such subcommand ``. An entry for a
listed subcommand whose name does not read as destructive has nothing to waive and changes nothing.

`anc` refuses an entry for `delete`, `destroy`, `purge`, or `wipe`, in any case and whether or not the help lists it. P5
says a declaration cannot cover those names, so the subcommand stays in the audit and needs a confirmation flag. The
row's evidence says `` `delete` in .anc.toml [p5].not_destructive was refused `` and gives that reason. The refusal
compares the whole name: `delete-key` or `purge-cache` can still be declared.

`domain_verbs`: `p6-may-standard-names` passes when most subcommand names are standard verbs. A declared verb counts
beside the built-in list. Entries are lowercase; they are compared with the lowercased subcommand name. A pass that
needed a declared verb carries `using_domain_verbs` and `domain_match_count` on the row.

A key `anc` does not know is ignored. A known key with a value of the wrong type, such as
`confirm_flags = "--noconfirm"`, is a parse error.

### Where `anc` looks

`anc` finds `.anc.toml` from the audit target's location, never from the directory you run it in. The files that apply,
lowest precedence first:

| Target                                       | Files                                                                            |
| -------------------------------------------- | -------------------------------------------------------------------------------- |
| A directory inside a git repository          | `~/.anc.toml`, then each `.anc.toml` from the repository root down to the target |
| A binary inside a git repository             | The same, starting from the directory that holds the binary's real file          |
| Any target outside a repository, under `~`   | `~/.anc.toml`, then each `.anc.toml` from `~` down to the target                 |
| Any target outside a repository, outside `~` | `~/.anc.toml`, then the `.anc.toml` in the target's directory                    |
| Any target with `--repo <PATH>`              | `~/.anc.toml`, then `<PATH>/.anc.toml`                                           |

A binary counts the same whether you pass its path or `--command` resolves it on `PATH`, and symlinks resolve first, so
a dev build linked onto `PATH` keeps its repository's config. The repository root is the nearest directory holding a
`.git` entry, so a linked `git worktree` checkout or a submodule is its own root.

The files merge. A list setting gathers every file's entries, each file's after the ones above it, and an entry listed
twice keeps its first position; evidence credits it to the nearer file, so a flag both your `~/.anc.toml` and the tool's
repository declare reads as the repository's. If any file in the chain cannot be read or parsed, no config applies: the
`p6-may-standard-names` warning names the failing file, such as `could not parse .anc.toml at crates/cli/.anc.toml`, and
a row another setting could have shaped ends its evidence with `No .anc.toml setting applied:` and the same message.

### `~/.anc.toml`

The file in your home directory applies under every audit, inside repositories too, as the lowest layer. Keep personal
vocabulary there. Two machines with different home files can score the same tool differently; CI runners have none.
`AGENTNATIVE_HOME_CONFIG` relocates the file. Evidence and the hint then name it `$AGENTNATIVE_HOME_CONFIG`, never the
path it holds, and when it names a file that does not exist, `anc` prints a `warning:` line on stderr and applies no
user-level file. A `json_probe` or `schema_command` here applies to every tool you audit, so point
`AGENTNATIVE_HOME_CONFIG` at a one-off file to declare either for a single run.

### A repository you fetched: `--repo`

A binary installed by a package manager or into a sandbox does not sit inside its repository. Fetch the repository, or
just its `.anc.toml`, and point `anc` at the directory; `anc` never fetches anything itself:

```bash
anc audit --command xr --repo /tmp/xr-src
AGENTNATIVE_REPO=/tmp/xr-src anc audit --command xr
```

`--repo` takes an existing directory. Anything else is a usage error (exit 2).

### The hint

When `p6-may-standard-names` warns and no `domain_verbs` applied, `anc` prints the line that clears the warning and the
two files it can go in, with what each one is for:

```text
  [WARN] Subcommand verbs follow community-standard names (p6-may-standard-names) (may)
         16/41 subcommand(s) follow standard verb names. Non-standard: post, like, ...
         hint: add `domain_verbs = ["post", "like", ...]` under `[p6]` in either file below; see https://github.com/brettdavies/agentnative-cli#configuration-anctoml
           - .anc.toml at the tool's repository root: travels with the tool; anc reads it from a checkout, or through --repo <checkout> for an installed copy
           - ~/.anc.toml: your own vocabulary; applies to every tool you audit on this machine
```

The repository's `.anc.toml` is where a tool's own vocabulary belongs: it travels with the tool, so every audit of the
repository applies it. For a target inside a repository or under `--repo`, the line names that repository's root. For a
target outside any repository, such as the installed tool above, it names the tool's own repository root, which `anc`
reads from a checkout or through `--repo`. `~/.anc.toml` holds your own vocabulary and applies to every tool you audit,
so a verb added there for one tool passes for all of them. `--output json` carries the same hint as `config_hint` on the
row.

## What a directory audit grades

A directory audit inventories every package in the repository, grades one binary that a package declares and has built,
and anchors the rest of the audit on that binary's package.

### The package inventory

`anc` reads the workspace declarations at the audit root: Cargo `[workspace] members` and `exclude`, npm or yarn
`workspaces`, the `packages` list of `pnpm-workspace.yaml` with its `!` exclusions, `go.work` `use`, and `uv`
`[tool.uv.workspace] members` and `exclude`. It then scans the tree for `Cargo.toml`, `pyproject.toml`, `go.mod`, and
`package.json`, so a repository with no root workspace file, or one mixing languages, is inventoried too.

The scan honors the repository's `.gitignore` files and `.git/info/exclude`, never your global excludes file, so a
repository inventories the same on every machine. It skips hidden directories, `target`, `node_modules`, `vendor`,
`venv`, `dist`, `build`, and `tests` unless `--include-tests` is set, and does not follow symlinked directories. A
directory holding two manifests is two packages; a Cargo manifest without `[package]` is a workspace root, not a
package. A workspace file `anc` cannot read prints a `warning:` line, and the scan still finds its packages.

### Which binaries count

A candidate is a bin that a package declares and that exists at its language's build location. Nothing counts just for
sitting in `node_modules/.bin`, `dist/`, or `build/`.

| Language | Declared bins                                                                                                                                                         | Built location                                                                                            |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Rust     | `[[bin]]` names; `src/main.rs` gives the package name; `src/bin/<name>.rs` and `src/bin/<name>/main.rs` give `<name>`; `autobins = false` turns the implicit ones off | `release/<name>` or `debug/<name>` in cargo's target directory; the newer of the two                      |
| Node     | a `bin` string gives the package name without its scope; a `bin` object gives its keys                                                                                | the declared file when executable, else `node_modules/.bin/<name>` in the package, then at the audit root |
| Python   | `[project.scripts]` keys                                                                                                                                              | `.venv/bin/<name>` in the package, then at the audit root                                                 |
| Go       | each directory holding `package main` gives its directory name                                                                                                        | `<name>` in that directory, then at the module root                                                       |

On Windows, Rust, Go, and Python names end in `.exe`, and the virtual environment's directory is `Scripts`.

The target directory is the one cargo builds into: `CARGO_TARGET_DIR` when it is set (a relative value is relative to
the current directory); otherwise the `target_directory` that `cargo metadata` reports at the audit root, which follows
`build.target-dir` in cargo's config files and the workspace the root belongs to; otherwise `target` at the audit root,
when cargo is not installed or gives no answer within 5 seconds. Without `CARGO_TARGET_DIR`, a package below the audit
root is looked for in its own `target` first, where cargo builds a crate outside the root's workspace.

### One binary, several, or none

With one candidate, `anc` grades it. With several, it exits 2 before running any audit and prints the command that
grades each one:

```text
error: found 2 built binaries here, and anc grades one per run; run one of these

  anc audit . --bin xr                  # xurl-rs, target/debug/xr
  anc audit . --bin xdk-consumer-check  # xdk-consumer-check, target/debug/xdk-consumer-check

Usage: anc audit [OPTIONS] [PATH]
```

That holds for a single crate with several `[[bin]]` targets too: a repository or crate that builds more than one binary
exits 2 until `--bin` names one. Each printed command keeps the flags you passed, so `anc audit . --principle 6` offers
`anc audit . --principle 6 --bin xr`. Under `--output json` the error is the usage envelope with
`"error": "binary-ambiguous"`, a `candidates` array of `name`, `package`, `path` (relative to the audit root when the
build is under it), and `command`, and a `next_step` of `choose-bin` whose `template` ends in `--bin <name>`. When two
candidates share a name, each is offered by its path.

`--source` runs no binary, so it needs no choice: with several candidates and no `--bin`, the source and project audits
run with nothing graded.

With none, the source and project audits run, and the warning names any bins the packages declare but have not built,
the cargo target directories searched for the Rust ones, and the ways forward: build one, audit a built binary by path,
or audit an installed one with `--command`.

`--bin <NAME>`, or `AGENTNATIVE_BIN`, picks a candidate by name or by the path `anc` printed for it. It is unrelated to
`--binary`, which runs only the behavioral audits:

```bash
anc audit . --bin xr            # grade xr when the repository builds several binaries
anc audit . --binary            # behavioral audits only, of the one built binary
anc audit . --bin xr --binary   # both
```

`--bin` needs a directory target: beside `--command` or a binary path it is a usage error.

### What gets audited

Behavioral audits probe the graded binary. Source audits run for every language present, Rust and Python today, over
that language's files under the audit root, with the scan's skip rules; when both languages run an audit for the same
requirement, the scorecard keeps the more severe result. They also skip example programs: an `examples` directory beside
a package manifest or at the audit root builds apart from the binary and never ships in it, so it is not read, with or
without `--include-tests`. A source module named `examples` deeper in a package is still read. Manifest-reading project
audits, and the scorecard's tool name and version, read the graded binary's package. With nothing graded they read the
one package that declares a binary; when several do, those audits skip and name the packages.

## Auditing a Website

`anc web <target>` runs the [anc.dev](https://anc.dev) web-audit registry against a site from this machine. The hosted
auditor refuses a target it cannot reach, which is every localhost port, every private address and every internal
hostname; this is the same engine, the same checks and the same verdicts, run from where the site is reachable. No
runtime to install, and no browser. [What `anc web` Sends](#what-anc-web-sends) lists everything a run contacts.

```bash
# A local dev server (a scheme-less target defaults to https, local ones included)
anc web localhost:8787

# A public site
anc web anc.dev

# Score only the checks a given kind of site answers for
anc web anc.dev --site-type api

# Gate a script on one check; run `anc emit web-checks` for the ids
anc web anc.dev --check llms-txt

# The scorecard and nothing else on stdout
anc web anc.dev --output json

# List every passing and inapplicable row too
anc web anc.dev --verbose
```

A network target routes to `web` without naming it: `anc localhost:8787` and `anc anc.dev` work like `anc web …`. A
bare token routes only in three forms: with an explicit scheme; with an explicit port on `localhost`, an IP address, a
name under `.internal`, `.home.arpa`, `.local`, or `.lan`, or a name the next form covers; or as a dot-bearing token
with no path separator whose last label is a top-level domain in IANA's root zone and does not read as a file extension.
The extensions are the ones GitHub Linguist lists plus a short list of others, less the few top-level domains where real
sites plainly outnumber files, such as `.com` and `.org`. **A path that exists always wins**, so `anc ./anc.dev` audits
the directory, and `anc Dockerfile.dev:12` stays offline when `Dockerfile.dev` exists.

Anything else stays offline: `anc report.json`, `anc main.go`, `anc main.rs:42`, `anc flake.nix:12`, `anc Makefile:12`,
`anc .bashrc:12`, `anc python3.12:3`, and `anc printer.local` fail in milliseconds without opening a connection. Where
the token could name a site, the error names `anc web <target>`, which reaches a site the grammar leaves out, such as
`anc web example.rs`, `anc web printer.local`, or `anc web myserver:8080`.

A typo can still open a connection when the last label of a missing file is a top-level domain and does not read as an
extension, such as `notes.xyz`, with or without a line number (`Foo.xyz:12`). Pass a path that cannot read as a host
(`anc ./notes.xyz`) or name the verb (`anc audit notes.xyz`) to keep it offline.

A bare target says what it ran as. One that answers prints `warning: routed-to-web: <message>` on stderr, unless `-q` is
set, and a bare name that ends without a scorecard says in its error that a local path by that name does not exist. Its
next step keeps the form you typed, so a retry stays bare and sends no token. A web run's stderr warnings all take the
form `warning: <code>: <message>`, with `non-comparable`, `routed-to-web`, `token-not-sent`, and `contract-differs` as
the codes; `routed-to-web` also carries the notice that a bare target left `ANC_WEB_TOKEN` unread, which `-q` does not
hide and which names the command that sends it.

The report leads with the verdict, then the MUST misses, then the SHOULD and MAY misses. Each miss carries the fix:

```text
Verdict: WARN: warnings only (6 SHOULD or MAY misses)
Score: 71 relative · 20 global · 12 of 18 applicable checks passed
       relative to the checks that apply to this site; global measures it against a maximally agent-ready site.

Warnings (6 SHOULD or MAY):
  [WARN] Accept text/markdown content negotiation returns markdown (accept-markdown) (should)
         https://localhost:8799/ -> 200 (content-type "text/html" !~ /markdown|text/plain/)
         Goal: Honor Accept text/markdown on content URLs with raw markdown, not HTML chrome
         Fix:  Honor `Accept: text/markdown` on content URLs and return raw markdown rather than HTML chrome.
               Agents parse markdown far more reliably than a JS-rendered page. Serve the markdown twin at the
               same URL via content negotiation, invisibly to crawlers.
         Docs: RFC 7763 (text/markdown) <https://www.rfc-editor.org/rfc/rfc7763>
```

The line under the score says what the two scores measure, in anc.dev's words. Passing and inapplicable rows are a count
by default; `--verbose` lists them. `--quiet` drops them entirely, along with the score line's explanation.

Inside each section, the MCP checks come last, grouped by protocol lane as on anc.dev's result page. A lane heading
carries the lane's pass count over the whole report and a line saying what the lane covers:

```text
  MCP · Modern lane · 2026-07-28 (0/7 pass)
    header-routed and stateless; no initialize or session.
    [WARN] server/discover answers with server identity on the modern lane (mcp-server-discover) (should)
```

### Reading the Registry Offline

Three readers serve the compiled data with no network, so an agent has every id and every fix locally:

```bash
# Every check id, with its label, tier, keyword, site types, hint, and whether this build runs it (`ported`)
anc emit web-checks

# The web-scorecard JSON Schema (draft 2020-12), for validating `--output json`
anc emit web-schema

# The whole fix catalog: goal, markdown fix and doc links per check
anc emit web-remediation
```

### What `anc web` Sends

Every probe identifies itself with the same `anc-web-audit/…` User-Agent the hosted auditor sends, except the handful of
checks whose question *is* how a site treats a named client (a bare `curl`, an AI fetcher), which send that client's
User-Agent because that is what they measure.

The audit contacts the target, its `www.` or bare sibling, the hosts the target declares, and, for a public target, two
public DNS-over-HTTPS resolvers (`cloudflare-dns.com` and `dns.google`), which receive the target's hostname; nothing
else. A declared host is one the target's discovery documents name off the audited site: an MCP endpoint a server card
or the ARD manifest names, a card document the manifest lists by URL, an API host or description the api-catalog
anchors, or where the target's MCP path redirects its POSTs. An MCP endpoint on a declared host gets GETs for the
documents that could confirm it (a card at `<endpoint>/server-card`, its host's ARD manifest at `/.well-known/ard.json`
or the legacy `/.well-known/ai-catalog.json`, RFC 9728 protected-resource metadata) and receives wire probes only after
one of those documents on its own host names that exact endpoint; a POST is never re-sent off the audited site.
Following stops at the host, request, and time limits the site publishes, takes at most one redirect hop per declared
URL, and never reaches a host of another class than the target's. The scorecard's `declared_hosts` trail records how
each declared URL was treated. `--no-follow` leaves every declared host unrequested: rows that depend on a declared host
then report `n_a` (`follow-disabled`). It does not stop the sibling request below, or the fold.

A target whose host is a dotted domain name, over https, has a sibling: `www.example.com` for `example.com`, and
`example.com` for `www.example.com`. The audit asks the sibling for its root once, with one GET that reads only the
status and takes no redirect, and only when the sibling resolves to the target's class (public when the target's own
name does not resolve). When either root's first answer redirects over https to the other host, and the sibling resolves
to the target's class, the two hosts are one site, as on anc.dev: the checks run at the host the redirect lands on
(`target_url`), `tool.name` is the bare host, and `site_hosts` lists both hosts, bare first. A redirect between the two
hosts of that site stays on the site, and neither host counts as declared. When the target gives no answer and its
sibling does, the unreachable error names the sibling.

A run against a public target also sends one `GET https://anc.dev/api/web-audit/version`, beside the audit, to say when
this build's web-audit contract differs from the one anc.dev serves; a verdict here can then differ from anc.dev's. A
connection-level failure retries it, up to three attempts inside its deadline. The request names nothing about the
target and carries no token, `--no-external-dns` withholds it, and `--no-follow` does not. A failed read prints no note,
and `--verbose` says why. A run waits for the answer at most 1.5 seconds from its start. A difference prints a `Note:`
in a text report and `warning: contract-differs: ...` on stderr with `--output json` or `--check`. `--verbose` states
the result (`same`, `differs`, or `not checked` with its reason) under the report's header, or as `verbose: anc.dev
contract: ...` on stderr in those two modes. A `--quiet` run sends no request, so it never says the contracts differ; it
withholds the read without changing any row, where `--no-external-dns` also turns the `dns-aid` row `n_a`. A local or
private target's run never contacts anc.dev, and neither does an `http://` target's. An internal host on a routable
address reads as public, so its run does, unless it passes `--no-external-dns`.

An MCP endpoint that answers a token-less request with 401 gets one more read: its RFC 9728 protected-resource metadata,
on the endpoint's own host and over https, at most once per audit. The read goes to the URL the 401's
`resource_metadata` names when that URL is https on the endpoint's host, otherwise to the well-known locations. For an
endpoint below the root, one more read of a path no resource lives at rules out a gateway that answers metadata for any
path. A listed authorization server is never requested. When that metadata names the endpoint, the endpoint is present
and requires sign-in: rows that need a signed-in session report `n_a` (`auth-required`), and three sign-in rows score
the challenge, the listed authorization servers, and whether a `tools/list` without a token is refused. The scorecard's
`vantage` records where the audit ran (`network`: `public`, or `local` for a target on the machine's own network) and
whether it presented a token (`credentialed`).

A bearer token is sent only when its own channel names the URL host it belongs to, and only to an MCP endpoint of record
on exactly that host: `ANC_WEB_TOKEN_HOST` binds `ANC_WEB_TOKEN`, and `--token-host` binds `--token-stdin`. Otherwise
the token is not sent, and the run prints `warning: token-not-sent: <message>` on stderr. [Signing In to an MCP
Endpoint](#signing-in-to-an-mcp-endpoint) has the rule.

The `dns-aid` check queries public DNS-over-HTTPS resolvers, which would send a private hostname to a third party, so
for a local or private target, or one whose class could not be established, that row reports `n_a` with its reason
stated rather than querying. `--external-dns` opts in. `--no-external-dns` withholds the query for any target. Pass it
for an internal host on a routable address, such as an IP-allowlisted machine behind split-horizon DNS: it classifies as
public, so its hostname would otherwise reach those resolvers. The two flags override each other, and the last one wins.
DNS that answers in fake-IP mode from `198.18.0.0/15`, as Clash, mihomo, sing-box and Surge can, makes every target
audit as local there, and `--external-dns` restores the `dns-aid` row. Redirects are followed but never off the target's
own class: a hop from a local target to a public host, or to a cloud metadata address, is refused and recorded rather
than taken, and a target that is a cloud metadata address ends the run as `invalid-target`. A `localhost`, `.internal`
or single-label name is local by its name, so every address it resolves to has to be local too: one that answers with a
public address is refused, as a target or as a hop, and its refusal says so. With `HTTPS_PROXY`, `HTTP_PROXY`, or
`ALL_PROXY` set, requests to a public target go to the proxy by host name, and the proxy resolves the name. The
address-class check covers the address anc resolved, not the one the proxy connects to, so a run routed through a proxy
relies on that proxy's own reach.

Every request is HTTPS, at every vantage, local targets included; anc sends no plaintext request. A scheme-less target
defaults to `https`. An explicit `http://` target, or a root that redirects to `http`, ends the run as `insecure-scheme`
(exit 3) before anything is sent over plaintext. Inside a run, a URL on `http` is never requested
(`not requested: not https`), and a redirect to `http` is recorded as the answer rather than followed
(`redirect refused: <status> to <location>: not https`), the same refusals anc.dev makes. A surface served only over
plaintext scores no better than a missing one: a document that redirects to `http` reads `absent`
(`redirects to http; anc sends no plaintext request`). An `http` link in llms.txt is never requested
(`not https; anc sends no plaintext request`); it, or a link that redirects to `http`, makes `llms-txt-links` read
`noncompliant` unless a dead or broken link outranks it. The row's evidence names the link that decided it.

### Signing In to an MCP Endpoint

A run can present a bearer token for the audited MCP endpoint, so the rows anc.dev reports `n_a` (`auth-required`) are
evaluated and a correctly protected server can reach a global score of 100. The token comes from the `ANC_WEB_TOKEN`
environment variable, or from the first line of stdin with `--token-stdin`, never from an argument. Only a run that
names `web` reads the variable: a bare `anc localhost:8787` can be a typo, so it sends no token and, when the target
answers, says so on stderr. `--token-stdin` works in either form.

A token is sent only when its own channel names the URL host it belongs to. Set the variable beside its host for the one
invocation, rather than exporting it, or pipe the token in and name its host with the flag.

```bash
ANC_WEB_TOKEN="$TOKEN" ANC_WEB_TOKEN_HOST=mcp.example.com anc web mcp.example.com

anc web mcp.example.com --token-host mcp.example.com --token-stdin < token.txt
```

`ANC_WEB_TOKEN_HOST` binds `ANC_WEB_TOKEN`, and `--token-host` binds `--token-stdin`. An audited site can suggest a
`--token-host` value, so the flag alone never releases a token already in your environment. Beside `ANC_WEB_TOKEN_HOST`
the flag must name the same host, or nothing is sent. `ANC_WEB_TOKEN_HOST` does not bind a token on stdin.

The value is a URL host: a hostname with an optional port, and no scheme, path, query, or userinfo. It compares with the
endpoint's URL host case-insensitively with a trailing dot ignored, and no port means 443, so `mcp.example.com:8443`
matches only that port and `mcp.example.com` matches only 443. A value with anything else in it ends the run before any
request goes out (`invalid-token-host`, exit 2). `--token-host` is checked on every run. The run reads
`ANC_WEB_TOKEN_HOST` only to bind `ANC_WEB_TOKEN`, and an empty value counts as unset.

The token goes only to an MCP endpoint of record on exactly that host. The audited site's own endpoint outranks one it
declares, so a declared host gets the token only when the site has no endpoint of its own and that host confirms the
endpoint; naming the declared host while the site has its own endpoint sends the token nowhere. In every other case the
token is not sent: the run prints `warning: token-not-sent: <message>` on stderr, which `-q` does not hide, and the rows
report as they do without a token. The binding covers host and port, not path, so a host that routes tenants by path is
one host to it.

On that endpoint the token goes only to handshake and session requests (`Authorization: Bearer <token>`), and never to a
declared host's documents, the RFC 9728 metadata, a listed authorization server, any other check, or a redirect to
another origin. Whether the endpoint requires sign-in is still decided from what a client without a token is answered:
the run asks the two handshakes again without the token, and the `mcp-auth-enforced` row sends its `tools/list` without
one. The scorecard records `vantage.credentialed: true` only when a request carried the token, and never the token,
which no output, evidence line, or error prints. Every process anc starts, an audited binary or a `git clone` included,
runs without `ANC_WEB_TOKEN` or `ANC_WEB_TOKEN_HOST`.

A token that is empty (`empty-token`), or holds whitespace, a control character, or non-ASCII (`invalid-token`), ends
the run before any request goes out, exit 2. `--token-stdin` refuses a terminal stdin (`token-stdin-terminal`) rather
than wait on a prompt.

### Which Certificates `anc web` Trusts

A public target trusts the Mozilla roots bundled in the binary and nothing else, so a public site's verdict matches
anc.dev's and the machine's own trust store never changes it. A local or private target (localhost, a private or
link-local address, an IPv6 address outside the global unicast range, a `.internal` or single-label name, or a name that
resolves to one) also trusts the operating system's trust store, so a site signed by an internal CA or by a development
CA such as mkcert's works with no flags once that CA is installed on the machine.

`--ca-cert <FILE>` adds the root certificates in a PEM file to the trust set for any target, and may be repeated:

```bash
anc web https://intranet.test --ca-cert corp-root.pem
anc web https://localhost:8443 --ca-cert "$(mkcert -CAROOT)/rootCA.pem"
```

Chain and hostname verification always run; no flag turns them off. A file that cannot be read or holds no PEM
certificate fails before any request goes out (`invalid-ca-cert`, exit 2). A chain that leads to no trusted root ends
the run as `untrusted-certificate`, exit 3, naming the roots it was checked against: `bundled roots`, plus
`the OS trust store` for a local target and `--ca-cert roots` when any were passed. A certificate that fails any other
check, such as a name it does not cover, dates it is outside, or a CA flag on the server's own certificate, ends the run
as `invalid-certificate`, exit 3, with the TLS library's account of it in the message. `--ca-cert` adds a root and
waives no other check. A handshake that fails with no certificate at issue, such as a plain HTTP server on an `https`
target, ends as `target-unreachable` and quotes the TLS error.

### Two Scorecard Families

The two verbs emit different documents, and each `emit` verb serves its own schema:

| Verb        | Scorecard                                 | Schema                |
| ----------- | ----------------------------------------- | --------------------- |
| `anc audit` | the CLI scorecard (`schema_version` 0.10) | `anc emit schema`     |
| `anc web`   | the web scorecard (`schema_version` 0.5)  | `anc emit web-schema` |

The web scorecard is byte-identical to what anc.dev emits for the same target, which the conformance suite holds to a
committed corpus of the hosted engine's own output. Its `spec_version` and the registry version the run scored against
are named in the report header, so a local result can be compared with a hosted one by hand.

## The 8 Principles

agentnative audits your CLI against eight agent-readiness principles:

| # | Principle | What It Means |
| - | --------- | ------------- |
| P1 | Non-Interactive by Default | No prompts, no browser popups, stdin from `/dev/null` works |
| P2 | Structured Output | `--output json` exists, produces valid JSON, and the output schema is discoverable at runtime (`schema` subcommand or `--schema` flag) |
| P3 | Progressive Help | `--help` has examples, `--version` works |
| P4 | Actionable Errors | Structured error types, named exit codes, no `.unwrap()` |
| P5 | Safe Retries | `--dry-run` for write operations |
| P6 | Composable Structure | SIGPIPE handled, NO_COLOR respected, shell completions, SIGTERM cleanup |
| P7 | Bounded Responses | `--quiet` flag, no unbounded list output, clamped pagination |
| P8 | Discoverable Skill Bundle | Top-level `AGENTS.md` / `SKILL.md` with YAML frontmatter, `tool skill install [<host>]` for agent runtimes |

## Example Output

```text
P1 — Non-Interactive by Default
  [PASS] Non-interactive by default (p1-must-no-interactive) (must)
  [PASS] Flags advertise env-var bindings in --help (p1-must-env-var) (must)
  [PASS] Secret-bearing flags expose stdin or *-file companion (p1-must-secret-non-leaky-path) (must)
  [N/A ] Headless auth supported (p1-must-no-browser) (must)
         No call into a browser-launching crate (open, opener, webbrowser) found. The requirement applies to tools that authenticate through a browser-based flow; static credentials fall under p1-must-secret-non-leaky-path.
  [N/A ] Prompt calls guarded by a stdin TTY check (p1-should-tty-detection) (should)
         No call into a prompt library (dialoguer, inquire, rpassword, rustyline) found, so there is no prompt to suppress.
  [PASS] No interactive prompt dependencies (p1-must-no-interactive) (must)

P2 — Structured Output
  [PASS] Structured-output CLI exposes its schema at runtime (p2-must-schema-print) (must)
  [PASS] --json / --jsonl short aliases for --output (p2-should-json-aliases) (should)
  [PASS] Output schema exported to a stable file path (p2-should-schema-file) (should)

P6 — Composable Structure
  [PASS] Handles SIGPIPE gracefully (p6-must-sigpipe) (must)
  [PASS] Subcommand verbs follow community-standard names (p6-may-standard-names) (may)
  [PASS] TTY detection for color output (p6-must-no-color) (must)
  [PASS] Long-running CLI handles SIGTERM (p6-must-sigterm) (must)
  [PASS] Shell completions support (p6-must-completions) (must)

P8 — Discoverable Skill Bundles
  [PASS] Skill bundle has install path (`tool skill install [<host>]`) (p8-must-bundle-install) (must)
  [PASS] Top-level AGENTS.md / SKILL.md bundle present (p8-should-bundle-exists) (should)

Code Quality
  [PASS] No .unwrap() in source (code-unwrap)

70 audits: 60 pass, 0 warn, 0 fail, 0 opt_out, 2 n_a, 8 skip, 0 error

🏆 Score: 100% — your tool qualifies for the agent-native badge.
   Embed in your README:
     [![agent-native](https://anc.dev/badge/anc.svg)](https://anc.dev/score/anc)
   Convention: https://anc.dev/badge

exit 0: clean: no audit warned or failed
```

The badge hint appears in `text` output when a tool scores at or above the 70% eligibility floor. Below the floor, `anc`
prints nothing badge-related. The convention is to surface the embed only when earned.

## Three Audit Layers

agentnative uses three layers to analyze your CLI:

- **Behavioral**: runs the compiled binary, checks `--help`, `--version`, `--output json`, SIGPIPE, NO_COLOR, SIGTERM,
  exit codes. Language-agnostic. Isolate with `anc . --binary`.
- **Source**: ast-grep pattern matching on source code. Detects `.unwrap()`, missing error types, naked `println!`,
  closed-set rejection, and more. Supports Rust and Python. Isolate with `anc . --source`.
- **Project**: inspects files and manifests. Checks for `AGENTS.md` / `SKILL.md` bundle, recommended dependencies,
  dedicated error/output modules, output-schema file at the repo root. Runs alongside the other layers; no isolation
  flag.

`--binary` and `--source` are useful when one layer regresses and you want a focused gate (CI step for source quality,
release-gate against the compiled artifact). Without either flag, all three layers run together.

### How a behavioral probe runs

`anc` runs the binary directly, never through a shell, with stdin closed, a timeout, and a fixed terminal: `TERM=dumb`,
`COLUMNS=80`, `PAGER=cat`, and `NO_COLOR=1`. A probe inherits the rest of your environment except `ANC_WEB_TOKEN`,
`ANC_WEB_TOKEN_HOST`, and your display and desktop session bus. `DISPLAY`, `XAUTHORITY`, and `WAYLAND_SOCKET` are
removed, and `WAYLAND_DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` point at `/dev/null`, because a client left without them
connects to the default socket in `$XDG_RUNTIME_DIR`. On Linux and other X11 or Wayland systems, a GUI app probed with a
flag it does not handle cannot open a window or start a session service. On macOS a GUI app reaches the window server
without any environment variable, so there the process groups below are the containment.

On Unix each probe runs in a process group of its own. When the probe exits or times out, `anc` kills the group, so a
launcher that exits while the app it started keeps running takes the app with it. On Linux `anc` is also a child
subreaper while it audits: a process a probe moves out of its group, with `setsid` or a double fork as a detached GUI
app does, is reparented to `anc` and killed when the probe ends. macOS has no equivalent.

An interrupt, hangup, quit, or terminate signal sent to `anc` kills every running probe group before `anc` exits; a
signal `anc` was started ignoring, as under `nohup`, stays ignored. On Linux the handler also kills what the running
probe has already moved out of its group; elsewhere it does not reach such a process. A `SIGKILL` sent to `anc`, or to
its process group, reaches no probe group; on Linux the running probe itself is set to die with `anc`, but not what it
started, so send `SIGTERM` first.

`p3-version` runs `--version`, then a short alias (`-V`, `-v`, `-version`) only where the help declares it as a version
flag: on the `--version` definition, as in `-v, --version  Print version` or `--version (-V)  Print version`, or with a
description that names the version, as in less's `-V  ........  --version`. `-v, --verbose` declares no version alias.
An alias the help does not declare is never run. `p3-must-version` judges `--version` alone, and
`p3-should-version-short` judges the aliases, so a working `--version` with no alias passes the first row and warns on
the second. A `--version` that times out or crashes fails the first row and runs no alias, so the second row skips.

### How behavioral audits read `--help`

Several behavioral audits ask whether a help declares a flag (`--quiet`, `--force`, `--output`). `anc` answers from
definition lines: lines that start with a flag name and, usually, describe it. A usage synopsis, an example, or a
sentence that mentions a flag mid-line declares nothing, so a flag that appears only in `usage: tool [-q]` does not
count.

To have a flag count, print it on a line of its own, names first, with its description set off by two or more spaces or
a marker (`#`, `=`, `--`, or a colon), and spell it the way the requirement does. One dash stands for two only in a help
that declares no double-dash name, and a single letter counts only where its own description says what the audit asks
for. The rest of this section is the detail behind those rules.

Every name on a definition line is kept whole and spelled as the help prints it, and a row that names a flag quotes that
spelling:

| Help line                                                                           | Names read                                    |
| ----------------------------------------------------------------------------------- | --------------------------------------------- |
| `-force-copy             Suppress prompts about copying state data` (terraform)     | `-force-copy`                                 |
| `-n, --quiet, --silent` (GNU sed)                                                   | `-n`, `--quiet`, `--silent`                   |
| `-q, --[no-]quiet      suppress summary after successful commit` (git)              | `-q`, `--quiet`, `--no-quiet`                 |
| `-h,-H,--help,-help,-usage,/? = Print usage information and exit.` (cmake)          | `-h`, `-H`, `--help`, `-help`, `-usage`, `/?` |
| `-W<category>                 = Enable the specified category of warnings.` (cmake) | `-W`                                          |
| `-0, --http1.0                     Use HTTP/1.0` (curl)                             | `-0`, `--http1.0`                             |
| `-V/--version  Print the version`                                                   | `-V`, `--version`                             |
| `--version (-V)  Print the version`                                                 | `--version`, `-V`                             |
| `-cd   --print-config-dir   Print the config directory` (lazygit)                   | `-cd`, `--print-config-dir`                   |
| `-f FORMAT, -r FORMAT  --from=FORMAT, --read=FORMAT` (pandoc)                       | `-f`, `-r`, `--from`, `--read`                |
| `--ignore-files-only   --ignore option only ignores files` (files-to-prompt)        | `--ignore-files-only`                         |

A slash with no space around it joins two names, and names in parentheses one space after a flag's names are its
aliases, so `-V/--version` and `--version (-V)` each declare `-V` and `--version`. A slash before anything other than a
flag name, as in `-C/tmp`, joins nothing, and parentheses that hold anything but names, such as `(0-9)` or `(or -h)`,
are not aliases. Neither declares a name inside a description: ripgrep's `-e/--regexp flag, then ...` carries on the
description above it.

A value placeholder (`<FILE>`, `=false`, `N`, `[=WHEN]`) is never part of a name. A single letter matches only the same
letter: `-f` is not `-force-copy`, and `-v` is not `-version`. A single letter also counts for an audit only when its
own definition means what the audit asks for, through a long name the audit accepts on the same line or a description
that names the meaning: `-v  Increase verbosity` is a verbose flag, and `-v, --version  Print version` is not. A row
that sets a declared letter aside quotes the definition it read. This is the spec's rule, stated in its
`principles/flag-names.md`: a letter's definition is the line whose leading names declare it, so unzip's `-q`, printed
after `-n`'s description in `-n  never overwrite existing files         -q  quiet mode`, declares nothing.

Names can sit in a second column with no comma between the columns, as lazygit and pandoc print them. After a gap, text
that leads with a flag name and holds only names and placeholders is another column; text that reads on as a sentence is
the description, so the files-to-prompt line above declares one name. A description can also be set off by a marker in
place of a gap: `#` (Thor), `=` (cmake), `--` (ffmpeg), `-`, or a colon that ends the names, as in nmap's
`-iL <inputfilename>: Input from list of hosts/networks`.

A wrapped description line is not a definition, even when it starts with a dash. A line indented to the description
column of the definition above it carries on that description, so docker's `-1 for unlimited)` and the second line of

```text
  -v, --verbose...     Increase logging verbosity (-v for warnings, -vv for info, -vvv for debug,
                       -vvvv for trace)
```

declare nothing. The same holds for a description that starts on the line after its definition, as clap's long help, the
Go `flag` package and kubectl print it, and it holds across blank lines, because a description can run over several
paragraphs. A line left of the description column ends it. A flag that a help mentions only inside another flag's
description is not declared. Under a definition with no description, a line that declares a name at a column where names
start is a definition, not that description: `-x, --long` puts the long name four columns right of the short, so
`--format <FORMAT>` under an undescribed `-x` declares `--format`.

A definition can sit at any indent. rsync, ffmpeg and Miller print theirs at column 0, typer and broot print them as
rows of a box table with the short name in a cell of its own (typer marks a required option with `*` in a first cell,
which is not part of the name), Thor brackets its long names (`-f, [--force]`), and fzf has shorts that start with a
plus (`+x, --no-extended`). Text is read as a terminal shows it: without ANSI escapes, with groff's overstruck bold
collapsed, and with TABs expanded.

Two shapes need more than a leading dash, because usage lines wrap into them. Dash-led text at column 0 is a definition
only when a gap or a marker sets a description off from its names, or its description starts at the column the
definition above it uses; `--hide-secret flag. Please carefully consider ...` at column 0 is prose, and python's
`--help-all: print complete help information and exit` is a definition. A line that starts with a bracketed flag is a
definition only with a description set off the same way, so `[--recursive]` on a synopsis line of its own declares
nothing.

Three more dash-led shapes are text, not definitions, at any indent. A line under one that ends in a backslash carries
on an example command, so the `--recursive` under `aws s3 ls s3://amzn-s3-demo-bucket \` declares nothing. A line
indented to the arguments of the `usage:` line above it carries on the synopsis, where argparse and git wrap a long one,
unless a gap or a marker sets off a description of its own. A line that reads on as a sentence, directly under prose at
the same indent that has not ended its sentence, is the rest of that sentence:
`--human-readable and --summarize options. ...`. A row whose description a gap or a marker sets off is not a sentence,
so nmap's colon-described rows under its `Ex: ...` line are definitions.

One dash and two are the same name only where the help's own convention makes them so. In a help that declares no
double-dash name, the Go `flag` convention, a single-dash word meets an audit that asks for its double-dash spelling:
terraform's `-force` on `force-unlock` counts as `--force`. In a help that declares any double-dash name, a single-dash
word is a name of its own, and a row that misses for that reason says so:
`` `-verbose` is declared, but this help also declares double-dash names, so it does not count as `--verbose`. ``

These layouts are read the way they look rather than the way the tool means them:

- A paragraph that opens with a flag and reads as a sentence is read as a definition of the flags it opens with:
  terraform's `-state, state-out, and -backup are legacy options supported for the local` declares `-state`. No audit
  asks for those flags.
- An example command at definition indent, with no backslash on the line above it, is read as a definition.
- python3's rows with a placeholder and a spaced colon, such as `-c cmd : program passed in as string`, are not read,
  because `cmd` opens like a sentence at column 0.
- A synopsis printed on a line of its own under `Usage:`, and argparse's wrap of a long program name to column 7,
  declare their dash-led lines.
- `p1-must-env-var` does not count an environment variable printed bare in a column between a flag's names and its
  description (`--token   GH_TOKEN   API token`), because a value placeholder prints the same way
  (`--config-file  -c  CONFIG_FILE  Path`). `$GH_TOKEN` in that column, `[env: GH_TOKEN]`, or the name in the
  description counts.

If `anc` misreads your tool's help, file a
[false positive / false negative report](https://github.com/brettdavies/agentnative-cli/issues/new?template=false-positive.yml)
with the output of `<tool> --help`. The help text becomes a test fixture.

## Scoring

The public score reflects **shipped-binary behavior only**: only behavioral-layer audits enter the formula. Source- and
project-layer audits still run and still appear in the scorecard, but they do not move the score: what a tool's source
looks like does not change how an agent experiences the installed binary.

Every audit result lands in one of seven statuses. The score is a credit-weighted ratio over the behavioral rows that
verified something one way or the other (the *denominator set*):

| Status    | Credit | In denominator | Meaning                                          |
| --------- | -----: | -------------- | ------------------------------------------------ |
| `pass`    |    1.0 | yes            | Behavior present and correct.                    |
| `warn`    |    0.5 | yes            | Behavior present, partially correct.             |
| `fail`    |    0.0 | yes            | Behavior expected, absent or broken.             |
| `opt_out` |    0.0 | yes            | Behavior deliberately declined (counts against). |
| `n_a`     |    n/a | no             | Inapplicable: a conditional antecedent is unmet. |
| `skip`    |    n/a | no             | Unmeasurable: the probe could not determine.     |
| `error`   |    n/a | no             | The probe itself raised an exception.            |

With per-tier weights `w` (currently flat, with MUST = SHOULD = MAY = 1), `score_pct = round(100 × Σ w·credit / Σ w)`
over the denominator set. Badge eligibility floor: **70%**. The floor is deliberately low so the badge spreads the
standard; exclusivity is carried by four cohort bands the site renders: Exemplary (≥ 85), Strong (80–84), Solid (75–79),
Qualified (70–74). The eligibility floor is not a high gate. The formula, weights, floor, and bands are defined in the
spec's `principles/scoring.md` and held stable for at least six months from publication.

### Tier mapping

Each spec requirement is tagged MUST / SHOULD / MAY. A missing requirement maps to a different result status depending
on tier:

| Tier   | On miss | Example                  |
| ------ | ------- | ------------------------ |
| MUST   | `fail`  | `p1-must-no-interactive` |
| SHOULD | `warn`  | `p2-should-schema-file`  |
| MAY    | `warn`  | `p8-may-install-all`     |

### Dogfood

`anc` runs the same scoring on itself. Because the public score is behavioral-only, a source-only run has no rows to
score. It reports `0%` and ineligible by design, since there is no shipped-binary behavior to measure:

| Mode                   | Audits | Pass | Warn | Skip | Behavioral rows | Score | Eligible |
| ---------------------- | -----: | ---: | ---: | ---: | --------------: | ----: | -------- |
| `anc audit . --binary` |     44 |   36 |    0 |    8 |              44 |  100% | yes      |
| `anc audit . --source` |     25 |   24 |    1 |    0 |               0 |    0% | no       |
| `anc audit .` (full)   |     69 |   60 |    1 |    8 |              44 |  100% | yes      |

The score is identical in `--binary` and full mode: source and project audits add scorecard rows but never change the
number. The eight behavioral skips are probe limitations (`skip`), excluded from the denominator, so they neither help
nor hurt the score.

## CLI Reference

When the first non-flag argument is not a recognized subcommand, one is inserted automatically: `web` when the argument
reads as a network target ([Auditing a Website](#auditing-a-website) states the rule), `audit` otherwise. `anc .`,
`anc -q .`, and `anc --command rg` all resolve to `anc audit …`, and `anc anc.dev` to `anc web anc.dev`. A directory
named `web` needs a path form, `anc ./web`. Bare `anc` (no arguments) still prints help and exits 2: a deliberate
fork-bomb guard for when agentnative dogfoods itself.

```text
Usage: anc audit [OPTIONS] [PATH]

Arguments:
  [PATH]  Path to project directory or binary [default: .]

Options:
      --command <NAME>           Resolve a command from PATH and run behavioral audits against it
      --binary                   Run only behavioral audits (skip source analysis)
      --bin <NAME>               Grade this binary when the directory builds several
                                 [env: AGENTNATIVE_BIN=]
      --repo <PATH>              Read `.anc.toml` from this directory instead of the target's
                                 repository [env: AGENTNATIVE_REPO=]
      --source                   Run only source audits (skip behavioral)
      --principle <PRINCIPLE>    Filter audits by principle number (1-8)
      --output <OUTPUT>          Output format [default: text] [possible values: text, json]
  -q, --quiet                    Suppress non-essential output [env: AGENTNATIVE_QUIET=]
      --include-tests            Include test code in source analysis
      --jobs <N>                 Threads that read source files for source analysis, at least 1
                                 [env: AGENTNATIVE_JOBS=]
      --audit-profile <CATEGORY> Exemption category for the target [possible values:
                                 human-tui, file-traversal, posix-utility, diagnostic-only]
  -h, --help                     Print help
```

`--command` and `[PATH]` are mutually exclusive; pick one. `--command` runs behavioral audits only. Source and project
audits are skipped because there is no source tree to analyze.

`--audit-profile` suppresses audits that legitimately do not apply to a class of tool. Profiles: `human-tui` for TUI
apps like `lazygit` whose contract IS the TTY, `posix-utility` for stdin-primary tools like `cat`/`sed`/`awk`,
`diagnostic-only` for read-only tools like `nvidia-smi`, `file-traversal` reserved for upcoming subcommand-structure
relaxations on `fd`/`find`-class tools. Suppressed audits emit `Skip` with structured evidence. The full per-category
mapping lives in `coverage/matrix.json` under `audit_profiles[]`. Agents should read that file rather than scrape
`--help`.

### Exit Codes

`anc audit` and `anc web` return the same four codes, and every text report closes by naming the code it returns and
what earned it.

| Code | Meaning                                                 |
| ---- | ------------------------------------------------------- |
| 0    | Clean: no check warned or failed                        |
| 1    | Warnings only: a check warned, and none failed          |
| 2    | Failures present: a check failed, or a usage error      |
| 3    | Could not check: a check errored, or none applied       |

On the web path, a status becomes a warning or a failure through the tier the check carries: a MUST miss fails, a
SHOULD or MAY miss warns. On `anc audit`, each audit reports `fail` or `warn` itself; an audit that errored returns 3
even when another failed, and a suppressed (`--audit-profile`) or not-applicable audit counts toward no code.

Exit 2 also covers usage errors (bare `anc`, an unknown flag, mutually exclusive flags, an unknown `--check` id). Agents
distinguishing a usage error from a check failure should parse `stderr`, where a usage error prints `Usage:` in text
mode and a typed envelope in `--output json` mode, or call `anc --help` first to confirm the invocation shape.

On `anc audit`, a missing path, a command not on PATH, and a non-executable file also exit 2. Each prints an `error:`
line and the usage, or, under `--output json`, an envelope whose reason is `path-not-found`, `command-not-found`, or
`path-not-executable`, holding the path or command name as it was given.

On `anc web`, a target that is invalid, not https, unreachable, or serving an untrusted or rejected certificate also
exits 3, and so does a check the deadline cut short. That separates "nothing could be audited" from "the site has
failures", which is the distinction a CI gate needs. `anc web <target> --check <id>` returns the same table for one row,
so `3` there means the check could not run or does not apply to that site.

A bug in anc exits 3 too. On `anc web`, a check whose handler panics reports an `error` row and the run finishes. On
`anc audit`, an audit that panics reports an `error` row and the run finishes, except in a debug build, which ends the
run; a panic while parsing source files, a pass every source audit shares, ends the run. A panic anywhere else ends the
run at exit 3 with a `panic` error.

### Errors under `--output json`

Every error prints one JSON envelope on stderr: `kind` (`usage` or `runtime`), `error` (a stable kebab-case reason),
`message`, `exit_code`, and `next_step`, the recovery an agent can act on without parsing `message`. `anc skill install`
and `anc skill update` print theirs on stdout instead, with the reason in `reason` and the same `message` and
`next_step`. A `panic` always prints on stderr as `error`, on those two verbs too. The envelope is the last line of
stderr: under `--verbose` or `AGENTNATIVE_VERBOSE`, other lines come before it, a panic's own text included.
`next_step.action` is one of a closed set, and a newer release can add to it:

| `action`          | Carries                                                                                                                                                                                                                                            | Raised by                                                                                                                                                                                                                                                                             |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `show-help`       | `command`: the help of the subcommand the invocation reached, such as `anc audit --help`                                                                                                                                                           | parse errors, `missing-subcommand`, `app-error` (from `anc skill`, only when no host was named, as in `anc skill install` with neither a host nor `--all`), `invalid-ca-cert`, `empty-token`, `invalid-token`, `token-stdin-terminal`, `token-stdin-unreadable`, `invalid-token-host` |
| `choose-bin`      | `template`: the invocation with `--bin <name>`; `candidates` holds one runnable command each                                                                                                                                                       | `binary-ambiguous`, `unknown-bin`                                                                                                                                                                                                                                                     |
| `rerun`           | `command`: the same invocation without `--bin`                                                                                                                                                                                                     | `bin-needs-directory`                                                                                                                                                                                                                                                                 |
| `retry`           | `command`: the same invocation with `--verbose`, its roots included, once the site is up or its certificate fixed, or the failed host's `anc skill` command, once `anc.dev` answers                                                                | `target-unreachable`, `invalid-certificate`; `record-unreadable` and `download-failed` on a `curl` exit a later run can clear (5, 6, 7, 18, 22, 28, 52, 55, 56, 92)                                                                                                                   |
| `fix-target`      | `command`: `anc audit --help` or `anc web --help`, which shows the targets that verb accepts; for an `http` target, the same invocation on its `https` URL; when the target's `www.` or bare sibling answered, the same invocation on that sibling | `path-not-found`, `command-not-found`, `path-not-executable`, `invalid-target`, `insecure-scheme`, and `target-unreachable` when the sibling answered                                                                                                                                 |
| `list-checks`     | `command`: `anc emit web-checks`, every check id the build scores                                                                                                                                                                                  | `unknown-check`                                                                                                                                                                                                                                                                       |
| `add-ca-cert`     | `template`: the same invocation with `--ca-cert <FILE>`, the server CA's PEM file                                                                                                                                                                  | `untrusted-certificate`                                                                                                                                                                                                                                                               |
| `fix-environment` | `command`: the failed host's `anc skill` command, to run once the change `message` names is made, such as setting `HOME`, installing `curl`, or making a directory writable                                                                        | `home-not-set`, `curl-not-found`, `destination-not-empty`, `destination-is-file`, `write-failed`, an `app-error` at one `anc skill` host (such as an unreadable destination), and any other `curl` exit on `record-unreadable` or `download-failed`, such as a TLS trust failure      |
| `report-issue`    | `command`: the failed host's `anc skill` command, to run once the hosted package is fixed or `anc` upgraded; `docs` is the site's issue tracker                                                                                                    | `record-invalid`, `digest-mismatch`, `package-invalid`, and a redirect `curl` refused (exit 47)                                                                                                                                                                                       |
| `report-bug`      | `command`, or after `--token-stdin` a `template`: the same invocation with `--verbose`; `docs` is this repository's issue tracker                                                                                                                  | `panic`                                                                                                                                                                                                                                                                               |

A step carries `command`, runnable as printed, or `template`, whose placeholder you fill; never both. So an `anc web`
next step leaves out `--token-stdin`, which a printed line cannot carry and which the error's message names, and
`--verbose` stays out while `AGENTNATIVE_QUIET` is set, because the two conflict. `docs` links the README section that
explains the error, or, on `report-issue` and `report-bug`, the issue tracker to report it on. The offending input is
echoed beside the reason, less any password a URL-shaped value carries: `path` for `path-not-found`,
`path-not-executable`, and `write-failed`, `command` for `command-not-found`, `bin` for `unknown-bin` and
`bin-needs-directory`, and `argument` and `value` for parse errors when the parser reports them and for every `anc web`
error but `panic`, where `value` is the target (the URL probed, for `target-unreachable`, `untrusted-certificate`, and
`invalid-certificate`), the `--check` id, or the `--ca-cert` file. An `unknown-check` for a retired id also carries
`successor`, the id of the check that replaced it. An `app-error` at one `anc skill` host names that `host`, and the
`path` it could not read when there is one. A token error names `ANC_WEB_TOKEN` or `--token-stdin` as its `argument`,
and its `value` is never the token: empty, or `[redacted]` for a token that was read. `invalid-token-host` names
`--token-host <HOST>` or `ANC_WEB_TOKEN_HOST`. Its `value` is the value given to the flag, with any userinfo removed,
and `[redacted]` for the variable, which a swapped export can fill with the token.

### Shell Completions

```bash
# Bash
anc completions bash > ~/.local/share/bash-completion/completions/anc

# Zsh (writes to the first directory on your fpath)
anc completions zsh > "${fpath[1]}/_anc"

# Fish
anc completions fish > ~/.config/fish/completions/anc.fish

# PowerShell
anc completions powershell > anc.ps1

# Elvish
anc completions elvish > anc.elv
```

Pre-generated scripts are also available in `completions/`.

## JSON Output

```bash
anc audit . --output json
```

Produces a self-describing scoring run record (`schema_version: "0.10"`) with results, summary, coverage against the
eight principles, plus contextual metadata identifying which tool was scored, by which `anc` build, on which platform,
and how. Each scorecard conforms to the JSON Schema emitted by `anc emit schema` (also committed at
`schema/scorecard.schema.json`):

```json
{
  "schema_version": "0.10",
  "results": [
    {
      "id": "p3-must-top-level-examples",
      "label": "Help flag produces useful output",
      "group": "P3",
      "layer": "behavioral",
      "status": "pass",
      "evidence": null,
      "confidence": "high",
      "tier": "must",
      "audit_id": "p3-help"
    }
  ],
  "summary": {
    "total": 44,
    "pass": 16,
    "warn": 7,
    "fail": 2,
    "opt_out": 0,
    "n_a": 4,
    "skip": 15,
    "error": 0
  },
  "coverage_summary": {
    "must":   { "total": 28, "verified": 19 },
    "should": { "total": 22, "verified": 14 },
    "may":    { "total": 10, "verified": 10 }
  },
  "audience": "agent-optimized",
  "audit_profile": null,
  "spec_version": "0.8.0",
  "tool":   { "name": "rg", "binary": "rg", "version": "ripgrep 15.2.0" },
  "anc":    { "version": "0.7.0" },
  "run":    {
    "invocation": "anc audit --command rg --output json",
    "started_at": "2026-10-28T22:45:22.88779231Z",
    "duration_ms": 218,
    "platform":   { "os": "linux", "arch": "x86_64" }
  },
  "target": { "kind": "command", "path": null, "command": "rg" },
  "badge":  {
    "eligible": true,
    "score_pct": 78,
    "embed_markdown": "[![agent-native](https://anc.dev/badge/rg.svg)](https://anc.dev/score/rg)",
    "scorecard_url":  "https://anc.dev/score/rg",
    "badge_url":      "https://anc.dev/badge/rg.svg",
    "convention_url": "https://anc.dev/badge"
  }
}
```

- `results`: one row for each requirement that each audit that ran covers, so a requirement covered by two audits gets
  two rows. On those rows, `id` is the requirement ID from the spec registry, `tier` its level (`must`, `should`, or
  `may`), and `audit_id` the audit that produced the row; an audit that covers several requirements produces one row for
  each. An audit that covers none, such as `code-unwrap`, also produces one row, whose `id` is its own audit ID and
  whose `tier` is `null`. `status` is one of the seven in [Scoring](#scoring).
- `coverage_summary`: how many MUSTs/SHOULDs/MAYs the audits that ran actually verified, against the spec registry's
  totals. See `docs/coverage-matrix.md` for the per-requirement breakdown. Audits suppressed by `--audit-profile` do
  **not** count toward `verified`. Suppression means the requirement was not verified, even when the audit shows as Skip
  rather than running.
- `audience`: derived classification from 4 signal behavioral audits (`p1-non-interactive`, `p2-json-output`,
  `p7-quiet`, `p6-no-color-behavioral`). Emits `agent-optimized` (0-1 Warns), `mixed` (2 Warns), or `human-primary` (3-4
  Warns). Returns `null` when any signal audit failed to run (source-only mode, missing runner, or `--audit-profile`
  suppression). Informational only; never gates totals or exit codes. Values serialize as kebab-case to match
  `audit_profile`'s format within the same JSON document.
- `audience_reason`: present only when `audience` is `null`. Values: `suppressed` (at least one signal audit was masked
  by `--audit-profile`) or `insufficient_signal` (signal audit never produced, e.g. source-only run). Additive to schema
  `0.2`; older consumers feature-detect.
- `audit_profile`: echoes the applied `--audit-profile <category>` flag value (`human-tui`, `file-traversal`,
  `posix-utility`, or `diagnostic-only`). `null` when no profile is set. See `coverage/matrix.json` under
  `audit_profiles` for the committed per-category mapping of which audit IDs each profile suppresses.
- `tool`: identifies what was scored. `name` is always present and follows a four-tier fallback (command name, binary
  basename, manifest package name, project directory basename) that matches the site registry's slug convention.
  `binary` is the executable basename when one is located; `null` for project-mode runs without a built artifact.
  `version` is best-effort: project-mode prefers the manifest version (`Cargo.toml`/`pyproject.toml`), command/binary
  mode probes `<bin> --version`, then each short alias its help declares as a version flag. `null` when probing failed
  or was declined by the self-spawn guard. The site's `registry.yaml` `version_extract` snippets remain authoritative
  for tools whose self-report is unreliable. Schema `0.4` addition.
- `anc`: identifies the `anc` build that produced the scorecard. `version` is the crate version at compile time.
  Informational, not a signed provenance signal. Pair with a Sigstore-signed release artifact when provenance is
  required. Schema `0.4` addition.
- `run`: run-level facts. `invocation` is the user's argv joined with shell-safe quoting, captured **before**
  default-subcommand injection so it reflects what the user typed (`anc .`, not `anc audit .`). `started_at` is RFC 3339
  UTC. `duration_ms` is wall-clock milliseconds. `platform.os` / `platform.arch` come from `std::env::consts`. Schema
  `0.4` addition.
- `target`: what `anc` was pointed at. `kind` is `"project"` (directory), `"binary"` (executable file), or `"command"`
  (PATH-resolved name from `--command`). `path` is the **basename** of the resolved target (project directory name or
  binary file name), never the absolute path, so home-dir usernames and employer directory layouts do not leak into
  scorecards committed to repos or posted by agents. `command` carries the user-supplied name for command mode. The
  unused field is always `null`, never missing. Consumer code can access both fields unconditionally. Schema `0.4`
  addition.
- `badge`: agent-native badge derivation from the live run. `score_pct` is the credit-weighted, behavioral-only
  leaderboard score (see [Scoring](#scoring)); `n_a` / `skip` / `error` and all non-behavioral rows are excluded from
  the ratio. `eligible` is true iff `score_pct >= 70` **and** a tool slug was derivable. `embed_markdown` is `null`
  below the floor (the convention is "do not nag" until earned). `scorecard_url` and `badge_url` are populated whenever
  a slug exists, even below the floor, so the site renders an SVG for every scored tool (a regression below the floor
  shifts color rather than 404s). `convention_url` always points at `https://anc.dev/badge`. Schema `0.5` addition.

- `evidence` on a `pass` row: what the audit matched, for an audit that names it (`p7-limit` names each list command and
  its limit flag), then, when an `.anc.toml` setting decided the pass, the setting, what it contributed, and the file
  that supplied it, such as `destroy accepts --noconfirm via .anc.toml [p5].confirm_flags`. The two parts are joined by
  a semicolon. A `p5-must-force-yes` row also names each `not_destructive` entry `anc` did not apply. `null` when the
  pass carries none of these. See [Configuration](#configuration-anctoml).
- `config_hint`: present only on a `p6-may-standard-names` warning when no `.anc.toml` declared `domain_verbs`. `files`
  lists where the setting can go, each as `{file, scope}`: `file` is `.anc.toml`, `~/.anc.toml`, or
  `$AGENTNATIVE_HOME_CONFIG` (never an absolute path), and `scope` is `repository` (the root of the repository this
  audit found, or the `--repo` directory), `tool-repository` (the root of the tool's own repository, for a target
  outside any repository; read from a checkout or through `--repo`), or `user` (applies to every audit on the machine).
  The repository's file comes first. `domain_verbs` lists the flagged verbs to add under `[p6]`, and `docs` links
  [Configuration](#configuration-anctoml). Schema `0.9` addition.
- `waivers`: present only on a `p5-must-force-yes` row, of any status, where `[p5] not_destructive` took a subcommand
  out of the audit. One `{subcommand, file}` per subcommand: `subcommand` as the help lists it, and `file` as evidence
  names it (`.anc.toml`, a repo-relative path, `~/.anc.toml`, or `$AGENTNATIVE_HOME_CONFIG`; never an absolute path).
  See [Configuration](#configuration-anctoml). Schema `0.10` addition.

> Publishing a scorecard? `run.invocation` may carry usernames or absolute paths from the machine that produced the
> scorecard. `target.path` is intentionally the basename only and is safe to commit. Review `run.invocation` before
> publishing. `anc` does not silently redact, since that would surprise users debugging their own runs.

## Contributing

Three shapes of contribution, in order of cost:

1. **Signal** (false-positive report, scoring bug, feature request, registry submission): file an issue with the
   matching template at
[github.com/brettdavies/agentnative-cli/issues/new/choose](https://github.com/brettdavies/agentnative-cli/issues/new/choose).
2. **Proposal** (new language auditor, scoring-engine rework, registry expansion): open a design issue first; the
   maintainer signs off before code lands.
3. **Code**: PR against `dev` (per branch discipline).

Local setup:

```bash
git clone https://github.com/brettdavies/agentnative-cli
cd agentnative-cli
git config core.hooksPath scripts/hooks  # fast checks on commit, full CI mirror on push
cargo test
cargo run -- audit .
```

The full tier breakdown, pre-push hook contents, and commit-message conventions live in
[`CONTRIBUTING.md`](./CONTRIBUTING.md). Cross-repo routing: principle-level discussion (MUST/SHOULD/MAY tier changes,
new principles, applicability clauses) goes to the
[spec repo](https://github.com/brettdavies/agentnative/issues/new/choose); site bugs (rendering, performance) to
[brettdavies/agentnative-site](https://github.com/brettdavies/agentnative-site/issues/new/choose).

## License

MIT OR Apache-2.0
