# Changelog

All notable changes to this project will be documented in this file.

## [0.9.4] - 2026-12-30

### Documentation

- Add `SECURITY.md`, with the private reporting channels, the surfaces the policy covers, and which releases get fixes. by @brettdavies in [#409](https://github.com/brettdavies/agentnative-cli/pull/409)
- Add `GOVERNANCE.md`, with who decides, how a change is made, how a disputed verdict is settled, and where security reports go.

**Full Changelog**: [v0.9.3...v0.9.4](https://github.com/brettdavies/agentnative-cli/compare/v0.9.3...v0.9.4)

## [0.9.3] - 2026-12-19

### Changed

- Describe `anc` as a website and CLI auditor in `anc --help` and the crate's crates.io description. by @brettdavies in [#392](https://github.com/brettdavies/agentnative-cli/pull/392)
- Update `anc web`'s checks, fixes and settings to match agentnative-site `0fb26dc3`. by @brettdavies in [#394](https://github.com/brettdavies/agentnative-cli/pull/394)

### Fixed

- Fix a passing llms.txt format or when-to-use row in `anc web` reading `<url> -> error`; it names what the row read. by @brettdavies in [#394](https://github.com/brettdavies/agentnative-cli/pull/394)

**Full Changelog**: [v0.9.2...v0.9.3](https://github.com/brettdavies/agentnative-cli/compare/v0.9.2...v0.9.3)

## [0.9.2] - 2026-12-15

### Changed

- Change `scripts/sync-spec.sh` to vendor the spec from agentnative-site's `src/data/spec/` at the site's latest release tag, and point links and issue routing away from the spec repo. by @brettdavies in [#389](https://github.com/brettdavies/agentnative-cli/pull/389)

**Full Changelog**: [v0.9.1...v0.9.2](https://github.com/brettdavies/agentnative-cli/compare/v0.9.1...v0.9.2)

## [0.9.1] - 2026-12-14

### Changed

- Update `anc web`'s checks, fixes and settings to match agentnative-site `39b0e04`. by @brettdavies in [#379](https://github.com/brettdavies/agentnative-cli/pull/379)
- Change the error for a missing path whose name ends in `.bazel`, `.cedar`, `.clle`, `.compact`, `.dax`, `.dml`, `.goose`, `.kerml`, `.lsf`, `.maple`, `.mill`, `.pkg`, `.pl1`, `.pli`, `.sysml`, `.veryl`, `.vim9`, or `.wsb`: GitHub Linguist lists these as file extensions, so the error no longer suggests `anc web <name>`. A name ending in `.sk` still routes to `anc web`. by @brettdavies in [#381](https://github.com/brettdavies/agentnative-cli/pull/381)

### Fixed

- Fix `p4-exit-codes`, `p7-naked-println`, `p4-process-exit`, `p1-headless-auth`, and `p7-output-clamping` flagging code inside an inline `#[cfg(test)]` item. Test code counts only with `--include-tests`, as it already did for `code-unwrap`, `p4-try-parse`, and `p1-prompt-tty-source`. by @brettdavies in [#380](https://github.com/brettdavies/agentnative-cli/pull/380)
- Fix `#![cfg(test)]` at the top of a file or module, which gated nothing for `p4-try-parse` and `p1-prompt-tty-source` and only the next item for `code-unwrap`. It gates the whole file or module for every audit that skips test code.

**Full Changelog**: [v0.9.0...v0.9.1](https://github.com/brettdavies/agentnative-cli/compare/v0.9.0...v0.9.1)

## [0.9.0] - 2026-12-14

### Breaking changes

- Route a bare `anc <name>` that is not an existing path and reads as a hostname, such as `anc missing.dev`, to `anc web`, which reaches the network; it exited 2 offline. Scripts that pass a path should call `anc audit`. by @brettdavies in [#291](https://github.com/brettdavies/agentnative-cli/pull/291)
- Reserve `anc web` as the website verb: a directory named `web` needs a path form, `anc ./web` or `anc audit web`.
- Change the `next_step` of an `app-error` at one host from `anc skill install` or `anc skill update`, such as for an unreadable destination: it is `fix-environment` with that host's `anc skill` command, for one host and under `--all` alike, where it was `show-help` with a help command that differed between the two. by @brettdavies in [#355](https://github.com/brettdavies/agentnative-cli/pull/355)
- Change the `anc audit --output json` error for a path that does not exist, a `--command` name not on PATH, and a file without execute permission: each was `app-error` with `kind: "runtime"` and a `show-help` next step, and is now `path-not-found`, `command-not-found`, or `path-not-executable` with `kind: "usage"` and a `fix-target` next step. The exit code stays 2, and every other `app-error` is unchanged. by @brettdavies in [#357](https://github.com/brettdavies/agentnative-cli/pull/357)

### Added

- Add `anc web <target>` to the default build and the released binaries: it audits a website for agent readiness from your own machine against the registry anc.dev runs, so a localhost, private, or internal site is auditable where it runs. `anc emit web-checks`, `anc emit web-schema`, and `anc emit web-remediation` print its check registry, its scorecard's JSON Schema, and its fix catalog. by @brettdavies in [#291](https://github.com/brettdavies/agentnative-cli/pull/291)
- Add `--no-external-dns` to `anc web`: it withholds the DNS-over-HTTPS checks for any target, for an internal host on a routable address whose name must not reach public resolvers. It and `--external-dns` override each other, and the last one wins.
- Add a `ported` field to `anc emit web-checks`, saying whether this build runs each check. by @brettdavies in [#293](https://github.com/brettdavies/agentnative-cli/pull/293)
- Add a `panic` error and a `report-bug` `next_step.action` to `--output json`: a panic that ends a run prints the envelope on stderr, on every verb, `anc skill` included. Its `message` names the anc version, the panic, and where it was raised, its `command` reruns the invocation as `anc --verbose`, which prints every panic as it happens, its `docs` is the issue tracker, and an invocation that read a token from stdin gets a `template` instead of a `command`. by @brettdavies in [#295](https://github.com/brettdavies/agentnative-cli/pull/295)
- Add a note to `anc web` reports when this build's web-audit contract differs from the one anc.dev serves, inline in text mode and as `warning: contract-differs: ...` on stderr in JSON and `--check` modes. `--verbose` states the result either way. Only a run against a public target makes this request to anc.dev, and `--quiet` and `--no-external-dns` withhold it. by @brettdavies in [#301](https://github.com/brettdavies/agentnative-cli/pull/301)
- Add `--token-host <host>` and `ANC_WEB_TOKEN_HOST` to `anc web`. `ANC_WEB_TOKEN_HOST` binds `ANC_WEB_TOKEN`, and `--token-host` binds a `--token-stdin` token. by @brettdavies in [#306](https://github.com/brettdavies/agentnative-cli/pull/306)
- Add `message` and `next_step` to every `anc skill install` and `anc skill update` error envelope. `next_step.command` is `anc skill <verb> <host>` for the host that failed, and `next_step.action` is `retry`, `fix-environment`, or `report-issue`. by @brettdavies in [#347](https://github.com/brettdavies/agentnative-cli/pull/347)
- Add the `write-failed` reason to the `anc skill` envelope for a write beside the destination that fails, from creating the skills directory to swapping the package in, with the `path` it failed on and `exit_code` 1. Such a failure, an unwritable `~/.claude` among them, printed a generic `app-error` and exited 2.
- Add three `anc audit --output json` error reasons: `path-not-found` for a path that does not exist, `command-not-found` for a `--command` name not on PATH, and `path-not-executable` for a file without execute permission. Each envelope holds the value as you passed it, under `path` or `command`, and a `fix-target` next step pointing at `anc audit --help`. by @brettdavies in [#357](https://github.com/brettdavies/agentnative-cli/pull/357)
- Add `host` and `path` to the `app-error` envelope that one `anc skill install` or `anc skill update` host prints under `--output json`, so under `--all` an agent can tell which host failed and which path it could not read. In text mode under `--all`, that error's `error:` line names the host too. by @brettdavies in [#359](https://github.com/brettdavies/agentnative-cli/pull/359)
- Add the `ard` check to `anc web`. It grades the ARD v0.91 manifest at `/.well-known/ard.json`, reads the legacy `/.well-known/ai-catalog.json` when `ard.json` answers no JSON, and marks a pass whose entries carry other than 2 to 5 `representativeQueries` with the new `representative-queries` advisory. by @brettdavies in [#360](https://github.com/brettdavies/agentnative-cli/pull/360)
- Add `successor` to the `anc web` `unknown-check` error when `--check` names a retired id, whose message now names the check that replaced it.
- Add `site_hosts` to the `anc web` scorecard: when a site's `www.` and bare hosts redirect to one another, `anc web` audits them as one site and lists both hosts, bare first. by @brettdavies in [#361](https://github.com/brettdavies/agentnative-cli/pull/361)
- Add `declared_hosts_omitted` to the `anc web` scorecard: how many declared hosts the `declared_hosts` trail leaves out. It is present only when the trail omits a host. by @brettdavies in [#363](https://github.com/brettdavies/agentnative-cli/pull/363)

### Changed

- Change `cargo install agentnative` to build `anc web`'s networking stack: it needs a C compiler, as the rest of the build does, plus `clang-cl` on Windows on Arm and NASM on 32-bit x86 Windows. `cargo install agentnative --no-default-features` builds without `anc web` and its stack. by @brettdavies in [#291](https://github.com/brettdavies/agentnative-cli/pull/291)
- Change the exit code of a panic that ends a run from 134 to 3, the exit table's could-not-check code. In JSON mode stderr carries only the envelope, with no raw panic text, unless `--verbose` or `AGENTNATIVE_VERBOSE` asked for it; in text mode it names the panic and the command to run before reporting it. by @brettdavies in [#295](https://github.com/brettdavies/agentnative-cli/pull/295)
- Change an explicit `--verbose` to override `AGENTNATIVE_QUIET`, and an explicit `--quiet` to override `AGENTNATIVE_VERBOSE`; each used to be refused beside the other's variable. `--quiet --verbose` together stays refused.
- Change `anc web` requests to advertise `accept-encoding: gzip` rather than `gzip, br`. by @brettdavies in [#296](https://github.com/brettdavies/agentnative-cli/pull/296)
- Shrink the release binary with `anc web` by about 200 KB. by @brettdavies in [#304](https://github.com/brettdavies/agentnative-cli/pull/304)
- Change `anc web` to send a bearer token only to an MCP endpoint of record on the host the token's own channel names. With no binding, a mismatch, or no endpoint on that host, it prints `warning: token-not-sent: ...` and continues without the token. by @brettdavies in [#306](https://github.com/brettdavies/agentnative-cli/pull/306)
- Change `vantage.credentialed` to be true only when a request carried the token.
- Change the `anc audit` error message for a path it cannot resolve for a reason other than not existing, such as a permission-denied directory: it names the OS error instead of saying the path does not exist. by @brettdavies in [#357](https://github.com/brettdavies/agentnative-cli/pull/357)
- Change the `anc web` check id `ai-catalog` to `ard`. `ai-catalog` is retired with `ard` as its successor. by @brettdavies in [#360](https://github.com/brettdavies/agentnative-cli/pull/360)
- Change `anc web` to also ask the target's `www.` or bare sibling for its root, with one status-only request sent only when the sibling resolves to the target's address class. On a fold, `target_url` is the host the redirect lands on and `tool.name` is the bare host, whichever host you named; a `target-unreachable` error whose sibling answered names it and gives `anc web <sibling>` as its next step. by @brettdavies in [#361](https://github.com/brettdavies/agentnative-cli/pull/361)
- Change `robots` and `sitemap` to fail an HTML page served at `/robots.txt` or `/sitemap.xml`, pass `sitemap` only for an XML sitemap, an RSS or Atom feed, or a text list of URLs, and pass `content-signals` for a `Content-Signal:` line scoped to a path.
- Change MCP card auth detection so a card with `required: false` and no scheme declares no authentication.
- Change `p2-must-output-flag` to find a JSON output flag declared two command levels below the root, such as `gh project close --format`, as well as one at the top level or on a subcommand. A tool like gh moves `p2-must-output-flag` from `opt_out` to `skip` (found, not verified), and `p2-must-schema-print` follows from `n_a` to `skip`. No row moves to `pass`. On gh 2.106.1 the score moves from 69 to 71, over the 70 badge floor, because the `opt_out` row leaves the denominator. The `opt_out` evidence names how many subcommands and commands below them it read. by @brettdavies in [#362](https://github.com/brettdavies/agentnative-cli/pull/362)
- Change `anc web` row evidence to name the first five items of a list the audited site supplied, then `and <n> more`, and to cut a site-supplied value at 200 characters, matching the anc.dev scorer. by @brettdavies in [#363](https://github.com/brettdavies/agentnative-cli/pull/363)
- Change `anc web` to audit a target in a documentation, benchmarking, IETF protocol, 6to4 relay, multicast or reserved IPv4 range (`192.0.2.0/24`, `198.18.0.0/15`, `224.0.0.0/4`, and the rest anc.dev refuses) as a local target rather than a public one. by @brettdavies in [#365](https://github.com/brettdavies/agentnative-cli/pull/365)
- Update `anc web`'s checks, fixes and settings to match agentnative-site `7ae48a6`. by @brettdavies in [#373](https://github.com/brettdavies/agentnative-cli/pull/373)

### Fixed

- Fix `anc web` letting an audited site write escape sequences, line breaks, or bidirectional overrides to your terminal: text output shows them as U+FFFD in evidence, errors, and warnings. by @brettdavies in [#291](https://github.com/brettdavies/agentnative-cli/pull/291)
- Fix `anc web` ending at exit 134 with no scorecard when a check's handler panics: the run now finishes, with that check's row at `error`, naming where it panicked. by @brettdavies in [#295](https://github.com/brettdavies/agentnative-cli/pull/295)
- Fix `anc audit` losing the whole scorecard to a panic in one audit: that audit now reports an `error` row naming where it panicked. A panic while parsing source files, a pass every source audit shares, ends the run with the `panic` envelope.
- Fix `anc web` opening a new TLS connection after every brotli response, which made an audit of a CDN-hosted site slower than it needed to be. by @brettdavies in [#296](https://github.com/brettdavies/agentnative-cli/pull/296)
- Fix `anc web` reporting a failed read for a gzip response with bytes after its body, or with an empty body, instead of reading the response.
- Fix `anc web` waiting on the first bytes of a gzip response's body, up to the request's timeout, before it could read the status.
- Fix `anc web` discarding idle connections it would soon need, which cost extra TLS handshakes on every audit. by @brettdavies in [#297](https://github.com/brettdavies/agentnative-cli/pull/297)
- Fix `anc web` reporting an error for a healthy site when a request's every attempt landed on a connection the server had closed.
- Fix a retried `anc web` request running past its own timeout.
- Fix `anc web` connecting to whatever a name resolved to at connect time, rather than the address it had classified: a name that changed its answer between the two could reach an address the local-network rules never checked. by @brettdavies in [#298](https://github.com/brettdavies/agentnative-cli/pull/298)
- Fix `anc web` repeating a DNS lookup for every request and redirect hop, which took dozens of lookups for one audit.
- Fix `anc web` sending a target's hostname to public DNS-over-HTTPS resolvers when its own lookup of the target failed before the root fetch.
- Fix `anc web` probing hosts a target declares while it could not tell whether the target itself is public or local.
- Fix `anc web` connecting to a cloud metadata address through a name classed as local by its shape, such as `metadata` on a cloud VM's search domain.
- Fix `anc web` fetching a `localhost`, `.internal` or single-label name that resolves to a public address with the local trust set: the connection is refused and says why, and a target named that way ends as `invalid-target`.
- Fix `anc web` sometimes skipping the `www.` or bare sibling's root request when the audited root redirects to `http`. anc.dev always sends it. by @brettdavies in [#300](https://github.com/brettdavies/agentnative-cli/pull/300)
- Fix `anc web` treating GCP's `fd20:ce::254`, Oracle's `fd00:c1::a9fe:a9fe`, the EKS Pod Identity Agent's `fd00:ec2::23`, OpenStack's and Akamai's `fe80::a9fe:a9fe`, Akamai's `fd00:a9fe:a9fe::1`, Scaleway's `fd00:42::42`, Alibaba Cloud's `100.100.100.200` and Azure's `168.63.129.16` as ordinary hosts: they are now refused as cloud metadata endpoints, like `169.254.169.254`. by @brettdavies in [#303](https://github.com/brettdavies/agentnative-cli/pull/303)
- Fix `anc web` following a redirect to a NAT64, SIIT or 6to4 spelling of a metadata or private address, which classed as public.
- Fix `anc web` letting a public target reach an IPv6 address outside the global unicast range, such as a Teredo or NAT64 local-use address, or a metadata address spelled through Teredo, ISATAP or a NAT64 local-use layout.
- Fix `anc web` reporting a cloud metadata target as `target-unreachable` with a retry, by its address or by what its name resolved to: it now ends as `invalid-target`, naming the refusal.
- Fix the refusal for a `.internal` host other than `metadata.google.internal` calling it a metadata hostname.
- Fix `anc web` reporting a certificate it rejects as `target-unreachable`: a certificate for another name, outside its dates, or carrying a CA flag on the server's own certificate now ends the run as `invalid-certificate`, exit 3, and names the problem. by @brettdavies in [#305](https://github.com/brettdavies/agentnative-cli/pull/305)
- Fix `anc web` saying a server did not answer when it answered and the TLS handshake failed: the message now quotes the TLS error, and the hints say a plain HTTP server on that port cannot be audited.
- Fix the `untrusted-certificate` error under `--output json` naming no reason: its message now carries the TLS library's account, and a hint covers a `--ca-cert` file for a CA that was since regenerated.
- Fix the `next_step` of `target-unreachable` and `untrusted-certificate` dropping the run's `--ca-cert` files.
- Fix `anc web` sending `ANC_WEB_TOKEN` to whatever site it audits. Every process anc starts now also runs without `ANC_WEB_TOKEN_HOST`. by @brettdavies in [#306](https://github.com/brettdavies/agentnative-cli/pull/306)
- Fix `p6-must-no-pager` reading a word that only contains `pager`, such as `pagerank`, as a pager mention, so a help that says "Sort by name, size, or pagerank" moves from `warn` to `skip`. by @brettdavies in [#341](https://github.com/brettdavies/agentnative-cli/pull/341)
- Fix `p3-should-version-short` crediting a short alias whose description mentions "version" but names some other version: a tool with `-V  retain VMS version numbers` and a working `--version` moves from `pass` to `warn`, and anc no longer runs that `-V` for the row or to read `tool.version`. by @brettdavies in [#342](https://github.com/brettdavies/agentnative-cli/pull/342)
- Fix the Rust source audit for `p6-must-no-pager` reading a longer name, such as the `pagerank` crate or a `MyPager` type, as pager code, so a project that imports `pagerank` moves from `warn` to `pass`. by @brettdavies in [#343](https://github.com/brettdavies/agentnative-cli/pull/343)
- Fix the exit codes `anc audit --help` lists: 0 means no check warned or failed, 1 means a check warned and none failed, 2 means a check failed, a usage error, or a target that is a missing path, a command not on PATH, or a non-executable file, and 3 means a check errored or none applied. It no longer says every verb shares these codes, or lists an unreachable target, and `anc --help` says which verbs its exit codes belong to. by @brettdavies in [#346](https://github.com/brettdavies/agentnative-cli/pull/346)
- Fix the lockfile holding the yanked serde 1.0.229: `serde`, `serde_core`, and `serde_derive` move to 1.0.230. by @brettdavies in [#349](https://github.com/brettdavies/agentnative-cli/pull/349)
- Fix the closing line of an `anc audit` text report that exits 0: it read `exit 0: every applicable audit passed` even when audits reported `opt_out`, and now reads `exit 0: clean: no audit warned or failed`. by @brettdavies in [#354](https://github.com/brettdavies/agentnative-cli/pull/354)
- Fix `anc skill install --help` naming four of the six hosts in the HOST description; the possible values list every host. by @brettdavies in [#355](https://github.com/brettdavies/agentnative-cli/pull/355)
- Fix `anc skill install --dry-run` and `anc skill update --dry-run` reporting `would_succeed: true` for a destination the install cannot write; the dry run reports `write-failed` with the directory to fix, still writing nothing, and a failed dry run in text mode prints its error on stderr, so `eval $(anc skill install --dry-run <host>)` no longer runs it. On Windows only the directory structure is checked, and free space is never checked.
- Fix `anc skill install` and `anc skill update` downloading the package for a destination that is a link to a missing target and then failing to write; both runs, dry and live, report `destination-is-file` before any download.
- Fix `anc skill install --all` and `anc skill update --all` reporting `curl` exit 23 for every host after the first one whose directory could not take the download; each later host downloads for itself, and the message names the directory to fix.
- Fix `write-failed` reports naming the wrong path: a dangling link at a host's skills directory is named as a link to a missing target rather than the directory above it, and the text-mode `error:` line names the directory to fix rather than the destination.
- Fix the message for a skill destination `anc` cannot read, which named the failure but not the fix: it now ends with "once <path> can be read, run the command again". by @brettdavies in [#359](https://github.com/brettdavies/agentnative-cli/pull/359)
- Fix the `mcp-auth-servers` row passing an authorization server on a documentation, benchmarking, 6to4 relay, IETF protocol, multicast or reserved IPv4 address, or on Azure's `168.63.129.16`, which anc.dev refuses as private or reserved. by @brettdavies in [#364](https://github.com/brettdavies/agentnative-cli/pull/364)
- Fix `anc web` following a public target's redirect, or a URL in its documents, into one of those ranges. Such a hop is now refused, with anc.dev's reason. by @brettdavies in [#365](https://github.com/brettdavies/agentnative-cli/pull/365)
- Fix `anc web` hiding a panic in the sibling host's probe when the audited root redirects to `http`: the run now ends in the panic instead of reporting only the insecure-redirect failure. by @brettdavies in [#371](https://github.com/brettdavies/agentnative-cli/pull/371)
- Fix `p4-try-parse` flagging `.parse().unwrap()` inside `#[cfg(test)]` code; such calls count only with `--include-tests`, as for `code-unwrap`. by @brettdavies in [#374](https://github.com/brettdavies/agentnative-cli/pull/374)

**Full Changelog**: [v0.8.0...v0.9.0](https://github.com/brettdavies/agentnative-cli/compare/v0.8.0...v0.9.0)

## [0.8.0] - 2026-12-09

### Breaking changes

- Change `[p5] not_destructive` to refuse an entry for `delete`, `destroy`, `purge`, or `wipe`: P5 says a declaration cannot cover those names, so the subcommand stays in `p5-must-force-yes` and needs a confirmation flag, and the row's evidence names the refused entry. A file that declares one of them goes from waived to `fail` when that subcommand has no confirmation flag. rclone with all six of its destructive subcommands declared moves from `skip` to `fail`, on `delete` and `purge`. A longer name such as `delete-key` can still be declared. by @brettdavies in [#271](https://github.com/brettdavies/agentnative-cli/pull/271)
- Remove the `p6-agents-md` audit. `p8-should-bundle-exists` now gets one row per scorecard, from `p8-bundle-exists`, which accepts a top-level `AGENTS.md` or `SKILL.md` with YAML frontmatter. An oxipng checkout, which ships neither, loses its P6 `warn` row and keeps its P8 `opt_out` row. by @brettdavies in [#280](https://github.com/brettdavies/agentnative-cli/pull/280)
- Remove the `git-not-found` and `git-clone-failed` reasons from the `anc skill install` and `anc skill update` envelope. `anc skill install` needs `curl` on `PATH` and no longer needs `git`; a failure carries one of the new reasons below. by @brettdavies in [#330](https://github.com/brettdavies/agentnative-cli/pull/330)
- Change `destination_status` on `anc skill update` over an installed package from `absent` to `non-empty-dir`. A script that read `absent` as "the update found nothing there" now sees `absent` only when there was nothing there.
- Change `p5-must-force-yes` so a flag declared in `.anc.toml [p5] confirm_flags` no longer earns credit by name alone. It counts only where the subcommand's help line says it confirms without a prompt; otherwise the row names the flag and the file that declared it. by @brettdavies in [#333](https://github.com/brettdavies/agentnative-cli/pull/333)

### Added

- Add `anc audit --jobs <N>` (env `AGENTNATIVE_JOBS`) to set how many threads read source files; the default is the smaller of the core count and four. by @brettdavies in [#243](https://github.com/brettdavies/agentnative-cli/pull/243)
- Add a `waivers` field to `p5-must-force-yes` rows: P5 treats a tool author's declaration that a destructive-sounding subcommand lacks the destructive effect as the claim a grader applies, and each `[p5] not_destructive` entry anc applies now names the subcommand and the file that supplied it. biome with `not_destructive = ["clean"]` stays `skip`, and its row now carries `{"subcommand": "clean", "file": ".anc.toml"}`. Scorecard `schema_version` moves to 0.10. by @brettdavies in [#271](https://github.com/brettdavies/agentnative-cli/pull/271)
- Add the source audit `p1-prompt-tty-source`, which grades `p1-should-tty-detection`: a call into dialoguer, inquire, rpassword, or rustyline passes when a stdin TTY check guards it, warns when only stdout or stderr is checked or nothing is, and a project with no such call reads `n_a`. xh moves from `pass` to `warn`, because its `rpassword` prompt has no stdin guard. A prompt written by hand on `read_line` does not trigger it, so bird and xurl-rs read `n_a`. by @brettdavies in [#283](https://github.com/brettdavies/agentnative-cli/pull/283)
- Add the `curl-not-found`, `record-unreadable`, `record-invalid`, `download-failed`, `digest-mismatch`, and `package-invalid` reasons, and the `url`, `digest`, and `version` envelope keys. by @brettdavies in [#330](https://github.com/brettdavies/agentnative-cli/pull/330)

### Changed

- Change source audits to parse each file once per run and share it across every audit: a release `anc audit --source` takes about 0.8 s of CPU on a 2 MB Rust project (was 5 s) and about 2.2 s of wall time on a 28.7 MB one (was 40 s), with the same findings. by @brettdavies in [#243](https://github.com/brettdavies/agentnative-cli/pull/243)
- Report `spec_version: "0.7.0"` in scorecards, matching the agentnative-spec release whose text describes the P2 schema surface, the P3 subcommand-examples exemption, and the P5 confirmation flags the way `anc` already grades them. by @brettdavies in [#254](https://github.com/brettdavies/agentnative-cli/pull/254)
- Change the requirement text `anc emit coverage-matrix` prints for `p2-must-schema-print`, `p3-must-subcommand-examples`, and `p5-must-force-yes` to the spec v0.7.0 wording.
- Change the `p5-force-yes` row label to "Destructive subcommands require a confirmation flag", matching spec v0.7.0, which accepts a documented confirmation flag under any name. by @brettdavies in [#257](https://github.com/brettdavies/agentnative-cli/pull/257)
- Change `p3-version` to run a short version alias (`-V`, `-v`, `-version`) only when the tool's `--help` declares it as a version flag: on the `--version` definition, or with a description that names the version. A tool whose help declares none gets a warning that says so, and no undeclared alias is run against it. The scorecard's `tool.version` fallback follows the same rule. by @brettdavies in [#259](https://github.com/brettdavies/agentnative-cli/pull/259)
- Change `p2-must-output-flag`: `--format` counts as an output flag only when its definition names `json`, the test `--output-format` already takes, so fd's template `--format` moves from `skip` to `opt_out`. by @brettdavies in [#270](https://github.com/brettdavies/agentnative-cli/pull/270)
- Change `p2-must-json-errors`, `p4-should-json-error-output`, and `p2-should-consistent-envelope`: a JSON mode declared only on a top-level subcommand now puts these audits on that subcommand, and P2's rule applies under any flag that selects JSON, so kubectl's `p2-must-json-errors` moves from `skip` to `fail`.
- Change `[p5] not_destructive` to warn in the `p5-must-force-yes` evidence on an entry that is not lowercase or names no subcommand the help lists, and to leave that entry unapplied. biome with `not_destructive = ["Clean"]` stays `fail`, and its evidence now names the casing. by @brettdavies in [#271](https://github.com/brettdavies/agentnative-cli/pull/271)
- Raise the minimum supported Rust version (`rust-version`) to 1.96.0, the toolchain anc is built and tested with. by @brettdavies in [#272](https://github.com/brettdavies/agentnative-cli/pull/272)
- Change `p2-must-json-errors` and `p4-should-json-error-output`: a JSON error counts only on stderr, the stream both requirements name, so gog's `--json` error on stdout moves its rows from `pass` to `fail` and from `pass` to `warn`. by @brettdavies in [#274](https://github.com/brettdavies/agentnative-cli/pull/274)
- Change `p3-should-unprefixed-command-list`: a default-command line may add argument placeholders written as `[x]`, `<x>`, or an all-caps metavariable, so `tool FILE` no longer warns and `tool run FILE` still does. The row's evidence names each such line it did not count, as opencode's now does for `opencode [project]`. by @brettdavies in [#278](https://github.com/brettdavies/agentnative-cli/pull/278)
- Change `p7-should-limit`: `--max` and `--top` count only when their description names a count of returned items (`number of`, `results`, `items`). helm's `-m, --max int  maximum number of releases to fetch` keeps its credit, and a `--max <DEPTH>  Maximum directory depth` no longer earns any. by @brettdavies in [#282](https://github.com/brettdavies/agentnative-cli/pull/282)
- Change `p7-should-timeout`: the requirement now applies to a subcommand named for serving, watching, tailing, following, or streaming, or a tool whose own help describes it as a server or watcher. miniserve moves from `skip` to `warn`, watchexec moves from `skip` to `pass`, and `run` and `start` no longer trigger it, so docker moves from `warn` to `skip`.
- Change `p6-must-timeout-network`: `--deadline` and `--max-time` count beside `--timeout`, as P6 names them, so a Rust network tool whose only bound is `--max-time` moves from `warn` to `pass`.
- Change `p7-may-cursor-pagination`: `--page` and `--offset` no longer count, because positional pages drift when results change between calls, and P7 names `--after`, `--before`, and `--cursor`. helm moves from `pass` to `warn`.
- Change `p1-tty-detection-source` to cover `p6-must-no-color` and report under P6, the requirement it checks. Filter it with `anc audit --principle 6`. by @brettdavies in [#283](https://github.com/brettdavies/agentnative-cli/pull/283)
- Change `p1-must-no-browser`'s audit to apply to tools that authenticate through a browser-based flow: `p1-headless-auth` triggers on a call into a browser-launching crate (`open`, `opener`, `webbrowser`) and reads `n_a` without one, and it credits `--no-browser`, `--device-code`, `--remote`, and `--headless` only on an argument definition, with `--remote` and `--headless` needing a description about signing in when they have one. Its warning says to define a `--no-browser` flag that prints the sign-in URL or starts a device-code flow. xh, an API-key and password tool, moves from `skip` to `n_a`. by @brettdavies in [#285](https://github.com/brettdavies/agentnative-cli/pull/285)
- Change `p5-must-force-yes` to credit `--auto-approve`, `--assume-yes`, and `--confirm` only when the subcommand's help line says the flag confirms without a prompt, as P5's clause for a flag under another name sets. A `delete` whose only such flag is `--confirm <ID>  Confirm a pending order` moves from `pass` to `fail`, and terraform's `-auto-approve  Skip interactive approval` stays `pass`. by @brettdavies in [#286](https://github.com/brettdavies/agentnative-cli/pull/286)
- Change `p1-must-no-interactive` to stop crediting `--headless`, `--no-browser`, and `--device-code`, which pick an authentication path and leave a tool free to prompt; they keep their credit under `p1-must-no-browser`. A tool whose bare call blocks and whose only such flag is `--no-browser` moves `p1-non-interactive` from `pass` to `warn`.
- Change `p1-must-no-interactive` to credit `--assume-yes` under `p1-non-interactive`, the spelling P1 names beside `--no-interactive`. A tool whose bare call blocks and whose only such flag is `--assume-yes` moves from `warn` to `pass`.
- Change `anc skill install` and `anc skill update` to download the hosted skill package named by `https://anc.dev/skill.json`, check its length and SHA-256, and write it only once it passes every check. The dry-run `command` is now `anc skill install <host>`. by @brettdavies in [#330](https://github.com/brettdavies/agentnative-cli/pull/330)
- Change how a CLI whose errors are JSON by default, with no JSON flag, is graded: `p2-must-json-errors`, `p4-should-json-error-output`, and `p2-should-consistent-envelope` now grade it, as they grade one whose flag selects JSON. by @brettdavies in [#332](https://github.com/brettdavies/agentnative-cli/pull/332)
- Report `spec_version: "0.8.0"` in scorecards, matching the agentnative-spec release whose text describes the grading `anc` already applies. by @brettdavies in [#334](https://github.com/brettdavies/agentnative-cli/pull/334)
- Change the requirement text `anc emit coverage-matrix` prints to the spec v0.8.0 wording for the ten requirements whose text changes, and print `p7-should-timeout` as conditional on commands that can run unbounded.

### Fixed

- Fix evidence that spans several files printing its lines in a different order on every run; it now follows file path order. by @brettdavies in [#243](https://github.com/brettdavies/agentnative-cli/pull/243)
- Fix `p4-process-exit` passing `process::exit` calls in files whose name merely ends in `main.rs`, such as `domain.rs`; only files named `main.rs` are exempt. by @brettdavies in [#245](https://github.com/brettdavies/agentnative-cli/pull/245)
- Fix `anc audit` leaving processes running after it exits. On Unix each probe runs in its own process group, killed when the probe exits or times out. On Linux `anc` also adopts what a probe moves out of its group, as a detached GUI app does, and kills it when the probe ends. An interrupt, hangup, quit, or terminate signal sent to `anc` kills every running probe group first, and on Linux a SIGKILL to `anc` kills the running probe. by @brettdavies in [#259](https://github.com/brettdavies/agentnative-cli/pull/259)
- Fix probes inheriting the operator's display. `DISPLAY` and `XAUTHORITY` are withheld, and `WAYLAND_DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` point at addresses nothing listens on, so a GUI app run as a probe cannot open a window or start a session service.
- Fix the SIGPIPE probe waiting forever on a tool that stops writing after the partial read; it now ends at the probe timeout.
- Fix flag audits missing flags declared as a slash-joined alias (`-V/--version`, `-h/--help`) or a parenthesized alias (`--version (-V)`, `--help (-h)`): `anc` now reads both layouts as one definition that declares every name in it, so `p3-version` runs the declared short alias and a flag such as `-q/--quiet` counts for `p7-quiet`. by @brettdavies in [#261](https://github.com/brettdavies/agentnative-cli/pull/261)
- Fix the release changelog splitting a bullet across two lines when the PR body it came from uses Windows (CRLF) line endings; a body with CR-only line endings now contributes its own bullets instead of falling back to the PR title. by @brettdavies in [#262](https://github.com/brettdavies/agentnative-cli/pull/262)
- Fix `anc completions bash` so `--command <TAB>` completes command names from `PATH` rather than file names, as the completion files in the release archives already did. by @brettdavies in [#272](https://github.com/brettdavies/agentnative-cli/pull/272)
- Fix the coverage matrix heading for P8, which read `P8: Unknown`. It now reads `P8: Discoverable Through Agent Skill Bundles`. by @brettdavies in [#280](https://github.com/brettdavies/agentnative-cli/pull/280)
- Fix `p8-should-bundle-exists` on a repo with both `AGENTS.md` and `SKILL.md`: the verdict came from whichever file the directory listed first. Either file with frontmatter naming the tool now meets the requirement, so agentnative-skill, whose `SKILL.md` has frontmatter and whose `AGENTS.md` does not, moves from `warn` to `pass`. by @brettdavies in [#281](https://github.com/brettdavies/agentnative-cli/pull/281)
- Fix `p8-should-bundle-exists` warnings that printed the bundle's absolute path. They now print the file name.
- Fix Ctrl-C during an audit leaving a probe's child process running. A signal that landed while a probe was starting now reaches the probe's whole process group. by @brettdavies in [#284](https://github.com/brettdavies/agentnative-cli/pull/284)
- Fix the coverage matrix's dual-layer count, which counted any requirement with two verifiers. It now follows its definition, a behavioral verifier plus a source or project verifier, and reads 6 of 57 rather than 9. by @brettdavies in [#287](https://github.com/brettdavies/agentnative-cli/pull/287)
- Fix `p3-must-version` warning on tools whose `--version` works: it now judges `--version` alone, and `p3-should-version-short` judges the short aliases the help declares. A `--version` that exits non-zero still fails the first row, and the second row reads the aliases instead of copying that failure. A `--version` that times out or crashes leaves the second row at `skip`. by @brettdavies in [#290](https://github.com/brettdavies/agentnative-cli/pull/290)
- Fix an all-caps placeholder on a default-command line being read as a subcommand: for `tool FILE`, anc no longer runs `tool FILE --help` or grades `FILE` as a command, so `tool FILE` and `tool [file]` grade the same. by @brettdavies in [#292](https://github.com/brettdavies/agentnative-cli/pull/292)
- Fix `anc skill update` deleting the installed bundle when the clone fails: the install is kept until the new clone succeeds, and restored otherwise. by @brettdavies in [#314](https://github.com/brettdavies/agentnative-cli/pull/314)
- Fix `anc skill update --dry-run` reporting `destination-not-empty` and exit 1 for an existing install; it now reports the verdict the update itself reaches.
- Fix `anc skill update` replacing a symlinked install with a fresh directory; a link now stops at `destination-not-empty`, as an install does.
- Fix `p6-must-sigpipe` scoring `pass` for a tool whose `--help` crashes or hangs: a crash by any signal but SIGPIPE now fails the row, and a hang warns. by @brettdavies in [#315](https://github.com/brettdavies/agentnative-cli/pull/315)
- Fix `anc audit` waiting past the probe timeout, or hanging, on a tool whose `--help` prints fewer than 16 bytes and keeps running.
- Fix a process that a probed tool detached (for example with `setsid`) outliving `anc audit` on Linux when the audit is interrupted with Ctrl-C or terminated. by @brettdavies in [#317](https://github.com/brettdavies/agentnative-cli/pull/317)
- Fix `anc skill install` and `anc skill update` letting git variables in the environment (`GIT_TEMPLATE_DIR`, `GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_COMMON_DIR`) run a hook in the skill clone or write it outside its destination. by @brettdavies in [#318](https://github.com/brettdavies/agentnative-cli/pull/318)
- Fix `p6-must-sigpipe` passing a tool that crashes once its reader closes the pipe, such as a Rust tool whose `println!` panics on a broken pipe: the row now fails when that exit is non-zero, writes to stderr, and the full `--help` exits 0. A quiet non-zero exit and exit 141, a shell's report of a SIGPIPE death, still pass. by @brettdavies in [#319](https://github.com/brettdavies/agentnative-cli/pull/319)
- Fix `anc audit` hanging on macOS when a probed tool leaves a detached process (one that called `setsid`) holding its output: the audit stops waiting on that output 500 ms after the probe ends. by @brettdavies in [#322](https://github.com/brettdavies/agentnative-cli/pull/322)
- `p4-must-actionable-errors` reads a structured JSON error that a CLI writes to stdout when stderr is empty, and accepts a JSON error's remediation field as its hint. by @brettdavies in [#331](https://github.com/brettdavies/agentnative-cli/pull/331)

### Documentation

- Document exit code 3 in `AGENTS.md`: an audit that errored, or a run where none applied, exits 3. by @brettdavies in [#244](https://github.com/brettdavies/agentnative-cli/pull/244)
- Show a current scorecard in the README's JSON Output section (`schema_version` 0.9, `spec_version` 0.7.0), with the per-requirement `id`, `tier`, and `audit_id` fields and the `opt_out` and `n_a` counters. by @brettdavies in [#257](https://github.com/brettdavies/agentnative-cli/pull/257)
- Add "How a behavioral probe runs" to the README: the probe environment, process groups, the Linux subreaper, signal handling and its SIGKILL limit, and the `p3-version` alias rule. by @brettdavies in [#259](https://github.com/brettdavies/agentnative-cli/pull/259)
- Document the slash-joined and parenthesized alias layouts in the README's "How behavioral audits read `--help`" name table and the `p3-version` paragraph. by @brettdavies in [#261](https://github.com/brettdavies/agentnative-cli/pull/261)
- Document what anc's version number promises: `RELEASES.md` § Versioning names the surfaces a release's bump covers and the six changelog headings that set it. by @brettdavies in [#272](https://github.com/brettdavies/agentnative-cli/pull/272)
- Document that `p7-must-quiet` and the other audits that accept a single letter follow the spec's `principles/flag-names.md`: a letter counts only when the help line whose leading names declare it states the requirement's meaning, through an accepted long name on that line or a description that names it, and a requirement that names a letter does not credit it by name. No row moves: `-q  Quiet mode.` passes, and unzip's `-q`, printed after another flag's description, stays `warn`. by @brettdavies in [#273](https://github.com/brettdavies/agentnative-cli/pull/273)

### Security

- Fix RUSTSEC-2026-0649 (deserializing a `RawValue` from a map skipped JSON validation) and RUSTSEC-2026-0650 (parsing a `Value` from untrusted input could overflow the stack) by updating `serde_json` to 1.0.157. by @brettdavies in [#329](https://github.com/brettdavies/agentnative-cli/pull/329)

**Full Changelog**: [v0.7.0...v0.8.0](https://github.com/brettdavies/agentnative-cli/compare/v0.7.0...v0.8.0)

## [0.7.0] - 2026-10-27

### Breaking changes

- Change `anc audit` to exit 3 when an audit errored (was 2) or when no audit applied (was 0). Exit 2 now means failures or a usage error, and an errored audit outranks a failure, so a script that gates on `anc audit` reads 3 as "could not check the tool". by @brettdavies in [#227](https://github.com/brettdavies/agentnative-cli/pull/227)

### Added

- Add `[p5] confirm_flags` to `.anc.toml`: confirmation flags under other names (`-auto-approve`) count for `p5-force-yes` when the destructive subcommand's own `--help` lists them. by @brettdavies in [#147](https://github.com/brettdavies/agentnative-cli/pull/147)
- Add `[p5] not_destructive` to `.anc.toml`: subcommands a tool declares are not destructive (a cache `clean`) are left out of `p5-force-yes`.
- Add `[p2] json_probe` to `.anc.toml`: a safe read-only invocation anc runs to verify JSON output when its own probes cannot.
- Add `[p2] schema_command` to `.anc.toml`: a schema command under another name (`explain`) counts for `p2-schema-print`.
- Add build-provenance attestations for every release archive and `sha256sum.txt`, and an attested CycloneDX SBOM of `anc`. Verify a downloaded archive with `gh attestation verify <archive> --repo brettdavies/agentnative-cli --signer-workflow brettdavies/.github/.github/workflows/rust-release.yml`. by @brettdavies in [#154](https://github.com/brettdavies/agentnative-cli/pull/154)

### Changed

- Report `spec_version: "0.6.0"` in scorecards, matching the published spec that now defines `p3-should-unprefixed-command-list`. by @brettdavies in [#136](https://github.com/brettdavies/agentnative-cli/pull/136)
- Change `p3-subcommand-examples` to exempt subcommands that take no arguments or options of their own (no operand, no nested commands, no flag beyond `--help` and the top-level flags), naming the exempt subcommands in the evidence. A tool whose every probed subcommand is exempt reads `skip`. by @brettdavies in [#142](https://github.com/brettdavies/agentnative-cli/pull/142)
- Change passing rows of these audits to carry evidence naming the subcommands and flags they matched. by @brettdavies in [#143](https://github.com/brettdavies/agentnative-cli/pull/143)
- Change `p5-force-yes` to accept `--auto-approve`, `--assume-yes`, and `--confirm` as confirmation flags. by @brettdavies in [#147](https://github.com/brettdavies/agentnative-cli/pull/147)
- Change `p2-json-output` to read `skip` instead of `warn` when an output flag exists but no safe probe can validate JSON.
- Change a passing row's evidence to name the `.anc.toml` setting the pass relied on, after what the audit matched.
- Change how flag names in `--help` match: in a help that declares no double-dash name, a single-dash name such as terraform's `-force` or actionlint's `-color` counts as its double-dash spelling; in a help that declares any double-dash name it does not, and the row's evidence says which declared name did not count. by @brettdavies in [#165](https://github.com/brettdavies/agentnative-cli/pull/165)
- Change `.anc.toml` `confirm_flags` to follow the same rule, so terraform's `-auto-approve` meets the built-in `--auto-approve` without a declaration.
- `p7-must-quiet` warn evidence now reads `no option definition in --help declares --quiet or -q; usage lines are not read.` by @brettdavies in [#171](https://github.com/brettdavies/agentnative-cli/pull/171)
- `p1-flag-existence` warn evidence now reads `no option definition in --help declares a non-interactive flag (one of: ...); usage lines are not read.` by @brettdavies in [#172](https://github.com/brettdavies/agentnative-cli/pull/172)
- `p1-non-interactive` warn evidence now says what the bare call did and what was searched, for example `bare invocation timed out, so the binary may be waiting for interactive input, and no option definition in --help declares a non-interactive flag (one of: ...); usage lines are not read.` by @brettdavies in [#173](https://github.com/brettdavies/agentnative-cli/pull/173)
- `p2-must-output-flag` skip evidence names the flag and the help that declares it, and opt_out evidence names what was searched. `p2-must-schema-print` quotes the same text when it follows that row. by @brettdavies in [#178](https://github.com/brettdavies/agentnative-cli/pull/178)
- `p8-may-install-all` warn evidence now reads ``no option definition in `skill install --help` declares `--all`; usage lines are not read.`` by @brettdavies in [#179](https://github.com/brettdavies/agentnative-cli/pull/179)
- The `p4-should-structured-enum` warning lists every path the audit looked for, in `src/` and one directory below it. by @brettdavies in [#191](https://github.com/brettdavies/agentnative-cli/pull/191)
- Raise the minimum supported Rust version for building `anc` from source to 1.89. by @brettdavies in [#194](https://github.com/brettdavies/agentnative-cli/pull/194)
- `p2-must-output-flag` accepts `--output-format` where its definition names `json`, and the boolean `--json` and `--jsonl` aliases the spec names. A `--json` that takes a value, such as a field list or a request body, does not count. by @brettdavies in [#195](https://github.com/brettdavies/agentnative-cli/pull/195)
- The evidence of the three JSON error rows quotes the JSON-mode arguments the probe used. by @brettdavies in [#196](https://github.com/brettdavies/agentnative-cli/pull/196)
- A row that rejects a declared single letter for its meaning quotes the definition and says why. by @brettdavies in [#197](https://github.com/brettdavies/agentnative-cli/pull/197)
- The flag-presence rows' evidence says a flag named only in a usage line does not count. by @brettdavies in [#200](https://github.com/brettdavies/agentnative-cli/pull/200)
- `anc audit`'s text report closes by naming its exit code and what earned it, and `anc audit --help` prints the exit table. by @brettdavies in [#227](https://github.com/brettdavies/agentnative-cli/pull/227)

### Fixed

- Stamp the generated `CHANGELOG.md` section header in UTC, so `--from-dev-prs` and the git-cliff path agree on a release's date instead of differing by a day depending on the operator's timezone. by @brettdavies in [#137](https://github.com/brettdavies/agentnative-cli/pull/137)
- Fix `anc audit` missing a Rust project's binary when `CARGO_TARGET_DIR` or `build.target-dir` points outside the project: discovery looks where cargo builds, so the behavioral audits run and the scorecard gets an audience label instead of `insufficient_signal`. by @brettdavies in [#139](https://github.com/brettdavies/agentnative-cli/pull/139)
- Fix the no-binary warning to name the cargo target directories `anc` searched, so a missing build says where `anc` looked.
- Fix `p7-limit`, `p7-cursor-pagination`, `p7-timeout-behavioral`, and `p6-stdin-input` reading only the top-level `--help`: they read the subcommands that need the flag and name those subcommands in the evidence. by @brettdavies in [#143](https://github.com/brettdavies/agentnative-cli/pull/143)
- Fix `p7-limit` passing on a `-n` that is not a count, such as `-n, --namespace` or `-n, --dry-run`.
- Fix the list-command check counting every `show` and `get` subcommand as a list operation.
- Fix `p3-unprefixed-command-list` flagging a default-command line that carries only argument placeholders, such as `opencode [project]`.
- The `--command` example in `anc --help`, `anc --examples`, and `anc audit --help` now names `rg`, which resolves on PATH. It previously named `ripgrep`, the package name rather than the binary, so copying the advertised example exited 2 instead of producing a scorecard. by @brettdavies in [#146](https://github.com/brettdavies/agentnative-cli/pull/146)
- `code-unwrap` now reports `.unwrap()` calls written inside macro arguments and item-position macro bodies, such as `write!`, `format!`, `assert_eq!`, `log::info!`, `lazy_static!` and `thread_local!`. A passing row previously said nothing about those lines. by @brettdavies in [#149](https://github.com/brettdavies/agentnative-cli/pull/149)
- `code-unwrap` leaves the arguments of macros that never evaluate them alone, so `stringify!`, `concat!`, `cfg!` and `quote!` bodies are not reported, and a `macro_rules!` transcriber is exempt whether it is written at item position or nested inside another macro.
- A `.unwrap()` in test-only code stays exempt on the macro-interior surface: inside a `#[cfg(test)]`-gated macro body such as `thread_local!` or `lazy_static!`, inside a `cfg_if!` test branch, and when a comment or doc comment sits between `#[cfg(test)]` and the item it gates. `--include-tests` reports all of them. by @brettdavies in [#150](https://github.com/brettdavies/agentnative-cli/pull/150)
- A comment between `#[cfg(test)]` and the item it decorates no longer drops the exemption for that item's whole body, so a documented test module is exempt as an undocumented one already was.
- `code-unwrap` reports a `.unwrap()` written in a macro DSL that pairs keys with values, such as `serde_json::json!({ "id": v.unwrap() })`. Coverage no longer depends on where in the macro the call sits. by @brettdavies in [#159](https://github.com/brettdavies/agentnative-cli/pull/159)
- `code-unwrap` reads a nested macro's arguments in the same pass as its enclosing macro, so auditing deeply nested or generated macro code no longer costs time proportional to the square of its nesting depth.
- Read a help list's grouped command headings, so a tool that sorts its commands into sections (kubectl's `Basic Commands (Beginner):`, `Subcommands provided by plugins:`) has its whole command list graded rather than only the sections whose heading ends in `Commands:`. by @brettdavies in [#161](https://github.com/brettdavies/agentnative-cli/pull/161)
- Run every probe with a fixed `TERM`, `COLUMNS` and `PAGER` instead of inheriting the caller's shell, so a tool's score no longer depends on the terminal it was audited from. A tool that pages its help no longer blocks the probe.
- Fix single-dash flags being read by their first letter: `-force-copy` no longer counts as `-f`, `-no-color` as `-n`, or `-version` as `-v`, so terraform and cmake no longer pass `p7-should-verbose` through `-version`. by @brettdavies in [#165](https://github.com/brettdavies/agentnative-cli/pull/165)
- Fix aliases, `--[no-]x` pairs, dotted names and punctuation shorts being lost or truncated: `-n, --quiet, --silent` keeps all three names, `--[no-]quiet` declares `--quiet` and `--no-quiet`, and `--http1.0` and `--http1.1` stay distinct.
- Fix flag names in a second column being read as description text: lazygit's `-cd   --print-config-dir` declares both names, and pandoc's and shellcheck's `--format`, `--output` and `--color` are found. by @brettdavies in [#167](https://github.com/brettdavies/agentnative-cli/pull/167)
- Fix descriptions set off by a marker or a TAB being lost or keeping the marker: cmake's `= Explicitly specify a source directory.` reads as the description, as does the text after the TAB on a Go `flag` bool row.
- Fix wrapped description lines that start with a dash being read as flag definitions: docker's `-1 for unlimited)` and delta's mention of git's `--color-moved` no longer declare flags, and a flag named only inside another flag's description no longer counts as declared. by @brettdavies in [#168](https://github.com/brettdavies/agentnative-cli/pull/168)
- Fix descriptions that start on the line after their flag being lost: clap's long help, Go `flag` output and kubectl's TAB-indented descriptions are read as the flag's description.
- Fix flags going unread in help that does not indent its options with spaces: column-0 options (rsync, ffmpeg, Miller), box tables (typer, rich-click, broot), Thor's bracketed long names, fzf's `+x` shorts, and TAB-indented Go `flag` output are now read. by @brettdavies in [#169](https://github.com/brettdavies/agentnative-cli/pull/169)
- Fix ANSI escape sequences and groff overstrike in help output hiding flag names: broot's coloured table and `aws ... help` pages are read as a terminal shows them.
- Fix `p5-must-force-yes` crediting a flag declared in `.anc.toml [p5] confirm_flags` when the subcommand's help names it only in another flag's wrapped description. A declared flag confirms a subcommand when that subcommand's help defines it. by @brettdavies in [#170](https://github.com/brettdavies/agentnative-cli/pull/170)
- Fix `p7-must-quiet` passing for tools with no quiet flag. The row passed when `-q` appeared anywhere in `--help`, including inside `--no-quotes` or `--qps` and in a usage line. It now passes only when an option definition declares `--quiet` or `-q`. by @brettdavies in [#171](https://github.com/brettdavies/agentnative-cli/pull/171)
- Fix `p1-flag-existence` passing when a non-interactive flag such as `-y` or `--batch` appears only in a usage line, a sentence, or another flag's description. It passes when an option definition declares one. by @brettdavies in [#172](https://github.com/brettdavies/agentnative-cli/pull/172)
- Fix `p1-flag-existence` missing a gate flag in Go `flag` help, where `-batch` is printed with one dash.
- Fix `p1-non-interactive` passing a tool whose bare call blocks because its help contains a headless flag's characters: inside a longer flag (`--print-logs`, `--batch-size`), in a usage line, in an example, or in a sentence. A headless flag counts when an option definition declares it. by @brettdavies in [#173](https://github.com/brettdavies/agentnative-cli/pull/173)
- Fix `p1-non-interactive` missing a headless flag in Go `flag` help, where `-batch` is printed with one dash.
- Fix `p2-must-output-flag` treating a longer flag such as `--output-format`, `--output-file` or `--formatter` as `--output` or `--format`, and then probing with a flag the tool does not have. An output flag counts when an option definition declares `--output` or `--format`. by @brettdavies in [#178](https://github.com/brettdavies/agentnative-cli/pull/178)
- Fix `p2-must-output-flag` missing Go `flag` help that declares `-format` or `-output` with one dash. The safe probes now pass the flag as the help spells it.
- Fix `p8-may-install-all` passing when `skill install --help` only mentions `--all`: inside a longer flag such as `--allow`, in a usage line, or in another argument's description. It passes when an option definition declares `--all`. by @brettdavies in [#179](https://github.com/brettdavies/agentnative-cli/pull/179)
- Fix flags being read from a wrapped `usage:` synopsis, from an example command continued with a backslash, and from a sentence that wraps onto a flag name. None of those lines declares a flag. by @brettdavies in [#181](https://github.com/brettdavies/agentnative-cli/pull/181)
- Fix long-only flags going unread under a short flag that has no description, as clap prints an undocumented `-x` above `--format <FORMAT>`.
- Fix flags at column 0 going unread when a colon, not a gap, sets off their description, as python3 prints `--help-env: print help about Python environment variables and exit`.
- Fix `p7-must-quiet` passing on the partial output of a `--help` that crashed or timed out. The row warns that `--help` could not be run. by @brettdavies in [#182](https://github.com/brettdavies/agentnative-cli/pull/182)
- Fix `.anc.toml` `[p5] confirm_flags` entries written without dashes (`"noconfirm"`, `"y"`) no longer matching a flag.
- Fix required options going unread in typer and rich-click help, where the row is marked `*` in its first cell. by @brettdavies in [#183](https://github.com/brettdavies/agentnative-cli/pull/183)
- Fix `p1-must-env-var` passing when the only uppercase name near a flag is that flag's own value placeholder, as in `--iconv=CONVERT_SPEC`. A placeholder is not an environment variable; a `$NAME` beside the flag and a variable named in the flag's description still count. by @brettdavies in [#184](https://github.com/brettdavies/agentnative-cli/pull/184)
- Fix `p4-should-structured-enum` warning on a project whose error module is a directory (`src/error/mod.rs`, or a Python `src/errors/__init__.py` package). by @brettdavies in [#191](https://github.com/brettdavies/agentnative-cli/pull/191)
- Fix `p2-must-json-errors`, `p4-should-json-error-output` and `p2-should-consistent-envelope` probing with `--output json` on a tool whose help declares no such flag. They run when an option definition declares a JSON mode, an output flag whose definition names `json` or a `--json` alias, and probe with that flag as the help spells it. by @brettdavies in [#196](https://github.com/brettdavies/agentnative-cli/pull/196)
- Fix single-letter flags counting for an audit whatever their definition says: `-v, --version` no longer passes `p7-should-verbose`, and `-f, --file` no longer passes `p5-must-force-yes`. A letter counts when its definition declares a long name the audit accepts or its description names what the audit asks for. by @brettdavies in [#197](https://github.com/brettdavies/agentnative-cli/pull/197)
- Fix the three P8 skill-bundle rows passing, with no evidence, for a tool that ships no bundle when it is audited by command or binary path. They are n_a without a bundle file or a `skill` subcommand in `--help`, which lowers `badge.score_pct` for such tools. by @brettdavies in [#198](https://github.com/brettdavies/agentnative-cli/pull/198)
- Fix `p6-must-no-pager` reading "unless", "regardless" or "for more information" as a pager. `less` and `more` count only where the help names them as a pager. by @brettdavies in [#199](https://github.com/brettdavies/agentnative-cli/pull/199)
- Fix subcommands going unread from a help that lists them under capitalized headings with no colon and names each one with a trailing colon, as gh does. Subcommand-driven rows now evaluate on gh, and its `skill` subcommand counts for the P8 bundle rows. by @brettdavies in [#203](https://github.com/brettdavies/agentnative-cli/pull/203)
- Fix subcommands going unread from a help that lists them under a title-case or one-word heading with no colon (trivy, cf) or under an underlined heading with column-0 entries (direnv). Subcommand-driven rows now evaluate on those tools. by @brettdavies in [#206](https://github.com/brettdavies/agentnative-cli/pull/206)
- Fix the shell completions shipped in `completions/` describing `--color` with a link form the help no longer prints. by @brettdavies in [#228](https://github.com/brettdavies/agentnative-cli/pull/228)
- Fix the scorecard JSON Schema that `anc emit schema` prints: its root description named schema version 0.7, and its `BadgeInfo` description gave a `pass / (pass + warn + fail)` score and an 80 badge floor instead of the credit-weighted score and the floor of 70. by @brettdavies in [#239](https://github.com/brettdavies/agentnative-cli/pull/239)

### Documentation

- Document how to verify a download: `brew verify brettdavies/tap/agentnative` for a Homebrew bottle, and `gh attestation verify` with `--signer-workflow` for a release archive. Releases up to 0.6.0 carry no attestation. by @brettdavies in [#156](https://github.com/brettdavies/agentnative-cli/pull/156)
- Document the full-corpus before/after a maintainer runs before a scoring-engine change merges, beside the three-tool before/after contributors attach. by @brettdavies in [#164](https://github.com/brettdavies/agentnative-cli/pull/164)
- Document how behavioral audits read `--help` in the README: which lines declare a flag, that names are read whole, the dash rule, and how to report a misread. by @brettdavies in [#165](https://github.com/brettdavies/agentnative-cli/pull/165)
- Document name columns and description markers in the README's section on how behavioral audits read `--help`. by @brettdavies in [#167](https://github.com/brettdavies/agentnative-cli/pull/167)
- Document wrapped and next-line descriptions in the README's section on how behavioral audits read `--help`. by @brettdavies in [#168](https://github.com/brettdavies/agentnative-cli/pull/168)
- Document which lines count as definitions at any indent, and the gap a column-0 or bracket-led line needs, in the README's section on how behavioral audits read `--help`. by @brettdavies in [#169](https://github.com/brettdavies/agentnative-cli/pull/169)
- Document that the Homebrew formula installs the release's archive directly, with no bottle, and where to verify an archive against its attestation. by @brettdavies in [#176](https://github.com/brettdavies/agentnative-cli/pull/176)
- Document that a release does not wait on `agentnative-site`, which catches up after a scorecard schema change.
- The README's `json_probe` section says the output flag is read from option definitions, is passed as the help spells it, and that a longer flag such as `--output-format` is a different name. by @brettdavies in [#178](https://github.com/brettdavies/agentnative-cli/pull/178)
- The README's section on how behavioral audits read `--help` names the three text shapes, the long-column rule, and the colon among the description markers. by @brettdavies in [#181](https://github.com/brettdavies/agentnative-cli/pull/181)
- The README's `confirm_flags` section says an entry without dashes is read as a flag. by @brettdavies in [#182](https://github.com/brettdavies/agentnative-cli/pull/182)
- The README's section on how behavioral audits read `--help` notes that typer's `*` marker is not part of a name. by @brettdavies in [#183](https://github.com/brettdavies/agentnative-cli/pull/183)
- The README's `json_probe` section lists the accepted flags and the alias rule. by @brettdavies in [#195](https://github.com/brettdavies/agentnative-cli/pull/195)
- The README states the single-letter rule with an example. by @brettdavies in [#197](https://github.com/brettdavies/agentnative-cli/pull/197)
- The README says how to declare a flag so `anc` reads it, and lists the help layouts it reads the way they look rather than the way the tool means them. by @brettdavies in [#200](https://github.com/brettdavies/agentnative-cli/pull/200)

**Full Changelog**: [v0.6.0...v0.7.0](https://github.com/brettdavies/agentnative-cli/compare/v0.6.0...v0.7.0)

## [0.6.0] - 2026-10-02

### Added

- Recognize 12 more verbs in `p6-may-standard-names`: `archive`, `block`, `bookmark`, `follow`, `mute`, `reply`, `subscribe`, `unarchive`, `unblock`, `unfollow`, `unmute`, and `unsubscribe`. by @brettdavies in [#76](https://github.com/brettdavies/agentnative-cli/pull/76)
- Add `.anc.toml`, whose `[p6] domain_verbs` lists a CLI's own verbs for `p6-may-standard-names` to accept beside the built-in list.
- Add `using_domain_verbs` and `domain_match_count` (scorecard schema 0.8) to each row: present when `p6-standard-names` passes with help from `.anc.toml [p6] domain_verbs`, absent from every other row. by @brettdavies in [#83](https://github.com/brettdavies/agentnative-cli/pull/83)
- Fill a passing `p6-standard-names` row's `evidence` with the built-in versus `domain_verbs` ratio when `domain_verbs` helped, such as `"7/8 subcommands standard (3 via .anc.toml [p6].domain_verbs: [post, like, repost])"`; other passing rows keep `evidence: null`.
- Add the `p3-unprefixed-command-list` audit for the new SHOULD `p3-should-unprefixed-command-list`: a `--help` command list whose entries repeat the binary name warns with the offending entries named; a clap-shaped list passes; a tool whose help yields no subcommand names is not applicable; an examples section is never graded. by @brettdavies in [#95](https://github.com/brettdavies/agentnative-cli/pull/95)
- Add `--repo <PATH>` (or `AGENTNATIVE_REPO`) to `anc audit`: read `.anc.toml` from a repository you fetched for a tool installed elsewhere, such as a package-manager install in a sandbox. `anc` reads `<PATH>/.anc.toml` over `~/.anc.toml` and never fetches. by @brettdavies in [#114](https://github.com/brettdavies/agentnative-cli/pull/114)
- Add the `.anc.toml` lookup: every `.anc.toml` from the target's git repository root down to the target applies, so a directory, a built binary, a `--command` that resolves into a checkout, and a subdirectory of a multi-package repository all pick up the repository's `domain_verbs`. A binary is located by its real file, symlinks resolved.
- Add `~/.anc.toml`, which applies under every audit as the lowest-precedence layer; `AGENTNATIVE_HOME_CONFIG` relocates it. Scorecards can differ between machines whose home files differ. Evidence names a relocated file `$AGENTNATIVE_HOME_CONFIG`, and a relocated file that does not exist prints a `warning:` line on stderr.
- Void the whole config when any `.anc.toml` in the chain cannot be read or parsed, and name the failing file in the `p6-may-standard-names` warning.
- Add a hint to the `p6-may-standard-names` warning when no `.anc.toml` declared `domain_verbs`: text mode prints the `domain_verbs = [...]` line to add under `[p6]`, the two files it can go in with what each is for (the repository's `.anc.toml`, which travels with the tool, and `~/.anc.toml`, which applies to every tool you audit), and a link to the README section. JSON carries the same as `config_hint` on the row, with `files` naming each file and its `repository`, `tool-repository`, or `user` scope (scorecard schema 0.9). by @brettdavies in [#115](https://github.com/brettdavies/agentnative-cli/pull/115)
- Add a stderr warning when a workspace declaration (`Cargo.toml`, `package.json`, `pnpm-workspace.yaml`, `go.work`, or a `uv` `pyproject.toml`) cannot be read or names a member directory with no manifest. by @brettdavies in [#118](https://github.com/brettdavies/agentnative-cli/pull/118)
- Add binary discovery for workspace roots and nested packages: `anc audit .` at a Cargo, npm, yarn, `pnpm`, go.work, or `uv` workspace root, or at a repo mixing languages, now grades a binary that a package declares and has built, such as a member crate's `target/release/<bin>` in the shared target directory. Rust `src/bin/<name>.rs` bins count too. by @brettdavies in [#119](https://github.com/brettdavies/agentnative-cli/pull/119)
- Add `--bin <NAME>` (or `AGENTNATIVE_BIN`) to `anc audit`: choose which built binary a directory audit grades, by bin name or by the path `anc` prints for it. by @brettdavies in [#120](https://github.com/brettdavies/agentnative-cli/pull/120)
- Add `next_step` to every `--output json` error envelope: an `action` from a closed set (`show-help`, `choose-bin`, `rerun`) with a runnable `command` or a `--bin <name>` `template`, and a `docs` link. `unknown-bin` and `bin-needs-directory` echo the offending name as `bin`, and parse errors echo clap's `argument` and `value`.
- Add source audits for every language a directory audit finds: a repo mixing a Rust CLI and a Python package now gets both the Rust and the Python source audits. by @brettdavies in [#121](https://github.com/brettdavies/agentnative-cli/pull/121)

### Changed

- Change `p2-must-json-errors` to accept any error envelope that carries a discriminant, a type identifier, and a message, whatever the field names, instead of requiring the literal keys `error`, `kind`, and `message`. by @brettdavies in [#79](https://github.com/brettdavies/agentnative-cli/pull/79)
- Change scores for CLIs with a hand-written command list: ten audits that skipped on "no subcommands" now evaluate real names, and five that answered on no evidence now answer on real ones, so scores can move in either direction. herdr moves from 77 to 72 and stays badge-eligible. by @brettdavies in [#94](https://github.com/brettdavies/agentnative-cli/pull/94)
- Change scores for every CLI that lists commands in `--help`: the new SHOULD row enters the denominator, as a pass for clap-shaped lists and a warn for prefixed ones. herdr moves from 72 to 71 and stays badge-eligible; this repository gains a passing row. by @brettdavies in [#95](https://github.com/brettdavies/agentnative-cli/pull/95)
- Speed up audits of a CLI that hangs on `--version`: the version audit stops probing short aliases once `--version` fails, and the scorecard reuses that result instead of probing again. Against a hanging fixture the audit takes 7 s instead of 14 s. by @brettdavies in [#110](https://github.com/brettdavies/agentnative-cli/pull/110)
- Change Go binary discovery to the commands a module declares: each directory holding `package main` names a binary after itself, found in that directory or at the module root. by @brettdavies in [#119](https://github.com/brettdavies/agentnative-cli/pull/119)
- Change a directory audit that finds several built binaries, which `anc` graded on the first one it found, to exit 2 until `--bin` names one. Text output lists one command per binary that keeps the flags you passed and adds `--bin NAME`; `--output json` returns a `binary-ambiguous` usage error with a `candidates` array. `--source` runs no binary and needs no `--bin`. CI that runs `anc audit .` on a repository that builds several binaries sets `AGENTNATIVE_BIN` (or passes `--bin`) to keep running. by @brettdavies in [#120](https://github.com/brettdavies/agentnative-cli/pull/120)
- Change the no-binary warning to name the bins the packages declare but have not built, and how to proceed: build one, audit a built binary by path, or audit an installed one with `--command`.
- Change manifest-reading audits and the scorecard's tool name and version to read the graded binary's own package, so a Cargo workspace root reads the member crate that builds the binary. With no binary built and several packages declaring one, those audits skip and name the packages. by @brettdavies in [#121](https://github.com/brettdavies/agentnative-cli/pull/121)
- Change source audits to skip files the repository's `.gitignore` excludes, and anything under `node_modules`, `vendor`, `venv`, `dist`, or `build`. Repos with ignored or vendored source can see different source-audit results.
- Change source audits to skip example programs, an `examples` directory beside a package manifest or at the audit root, so a library's `cargo run --example` code no longer counts against the CLI.

### Fixed

- Exempt `.unwrap()` calls inside `#[cfg(test)]`-gated items (inline `mod tests`, gated helper functions, gated `impl` blocks) from `code-unwrap` by default; `--include-tests` restores the prior behaviour. by @brettdavies in [#77](https://github.com/brettdavies/agentnative-cli/pull/77)
- Resolve the `anyhow` (RUSTSEC-2026-0190) and `crossbeam-epoch` (RUSTSEC-2026-0204) advisories by bumping both crates in `Cargo.lock`. by @brettdavies in [#90](https://github.com/brettdavies/agentnative-cli/pull/90)
- Fix `anc audit --source` aborting with exit 101 when a matched line contains multi-byte characters (braille, CJK, emoji) near the evidence preview boundary; previews are now bounded by character count. by @brettdavies in [#92](https://github.com/brettdavies/agentnative-cli/pull/92)
- Fix the help parser so a hand-written `... commands:` block whose entries repeat the binary name yields the real top-level command names instead of no subcommands. by @brettdavies in [#94](https://github.com/brettdavies/agentnative-cli/pull/94)
- Fix `p5-force-yes` and `p5-read-write-distinction` classifying `format`, `transform`, `perform`, `confirm`, and `firmware` as destructive because they contain `rm`.
- Fix `p3-subcommand-examples` and `p6-standard-names` evidence to say whether no command block was found or a block was found but could not be read, instead of asserting the tool has no subcommands.
- Fix `p2-json-output` opting out without probing any subcommand on a CLI whose command list is hand-written.
- Fix audits of a CLI that hangs on a probe occasionally waiting for the CLI to exit on its own instead of stopping it at the probe timeout. A hung `--version` could stretch an audit by the length of the hang. by @brettdavies in [#109](https://github.com/brettdavies/agentnative-cli/pull/109)
- Fix Node projects grading whichever file `node_modules/.bin` listed first, often a dependency's tool such as `tsc`. `anc` now grades only the bins `package.json` declares, as the executable declared file or its `node_modules/.bin` link. by @brettdavies in [#119](https://github.com/brettdavies/agentnative-cli/pull/119)
- Fix Python projects grading any file under `dist/` or `build/`, such as a built wheel. `anc` now grades only `[project.scripts]` entries installed in `.venv/bin`. A project that relied on the old discovery can now find no binary; audit the binary by path or name it with `--command`.
- Fix `anc audit --principle` accepting values outside 1 to 8 and exiting 0 with an empty scorecard; it is now a usage error at exit 2 that names the range. by @brettdavies in [#124](https://github.com/brettdavies/agentnative-cli/pull/124)
- Fix `AGENTNATIVE_QUIET` and `AGENTNATIVE_VERBOSE` rejecting `1` and `0`: any value but `0`, `false`, `no`, `off`, or empty turns the flag on.

### Documentation

- Document where `anc` looks for `.anc.toml`, how nested files and `~/.anc.toml` combine, `--repo`, and the configuration hint with the two files it names, in a new README Configuration section linked from `anc audit --help`. by @brettdavies in [#116](https://github.com/brettdavies/agentnative-cli/pull/116)
- Document what `anc audit DIR` grades: the package inventory, which declared and built binaries count for each language, the `binary-ambiguous` stop and `--bin`, and which package the manifest-reading audits read, in a new README section. by @brettdavies in [#122](https://github.com/brettdavies/agentnative-cli/pull/122)
- Document the JSON error envelope and its `next_step` actions in a new README section, "Errors under `--output json`".
- Document that source audits skip example programs: an `examples` directory beside a package manifest or at the audit root.
- Correct the badge score formula and eligibility floor in `AGENTS.md` to match the scorer and the spec. by @brettdavies in [#123](https://github.com/brettdavies/agentnative-cli/pull/123)

**Full Changelog**: [v0.5.0...v0.6.0](https://github.com/brettdavies/agentnative-cli/compare/v0.5.0...v0.6.0)

## [0.5.0] - 2026-06-01

### Added

- Add `p2-raw-flag`, `p2-more-formats`, `p3-examples-subcommand`, `p6-color-flag`, `p7-verbose`, `p7-limit`, and `p7-cursor-pagination` behavioral checks. The two list-style checks (`p7-limit`, `p7-cursor-pagination`) vacuously skip when the target CLI has no list-style subcommand; the other five always run and produce Pass / Warn on flag presence in top-level `--help`. by @brettdavies in [#55](https://github.com/brettdavies/agentnative-cli/pull/55)
- `VersionCheck` now probes the short-alias family (`-V`, `-v`, `-version`) alongside `--version`. Pass when both work, Warn when only `--version` works (MUST satisfied, SHOULD missed), Fail when neither works.
- `AgentsMdCheck` now declares it covers `p8-should-bundle-exists`. The check already verified a subset of what P8 demands; this exposes the link to the coverage matrix.
- Add `p1-defaults-in-help` behavioral check. Scans `--help` for `[default: …]` / `(default: …)` / `default:` annotations. SHOULD-tier, universal. by @brettdavies in [#56](https://github.com/brettdavies/agentnative-cli/pull/56)
- Add `p1-rich-tui` behavioral check. Detects rich-TUI surface area via `--tui` / `--interactive` / `--ui` flags or spinner/progress/tui/ncurses/indicatif mentions in help text. MAY-tier, universal.
- Add `p3-about-long-about` behavioral check. Probes both `-h` and `--help` directly and Warns when the two outputs are byte-identical (no `long_about` defined). SHOULD-tier, universal.
- Add `p6-stdin-input` behavioral check. Gated on input-accepting subcommand verbs (process/parse/convert/transform/analyze/validate/format/lint/check); Warns when help text does not mention stdin or `-` as a path placeholder. SHOULD-tier, conditional.
- Add `p6-consistent-naming` behavioral check. Classifies subcommands against a common-verb list; Warns when verb-first and noun-first patterns mix. SHOULD-tier, conditional on 2+ user-defined subcommands.
- Add `p7-timeout-behavioral` behavioral check. Gated on long-running subcommand verbs (serve/daemon/watch/tail/monitor/follow/run/start/stream); Warns when no `--timeout` / `--deadline` / `--max-time` flag advertised. SHOULD-tier, conditional. Distinct from the source-layer `p6-must-timeout-network` which gates on network-library usage.
- 11 behavioral checks closing the remaining behavioral orphan coverage: structured exit codes, JSON error envelopes, consistent envelope shape, actionable error messages, JSON error output, subcommand examples, paired text+JSON examples, subcommand-shaped operations, force/yes on destructive subcommands, read/write surface distinction, and TTY-aware verbosity. by @brettdavies in [#57](https://github.com/brettdavies/agentnative-cli/pull/57)
- Top-level `--verbose` / `-v` flag (env `AGENTNATIVE_VERBOSE`) for diagnostic escalation, mutually exclusive with `--quiet`. by @brettdavies in [#58](https://github.com/brettdavies/agentnative-cli/pull/58)
- Top-level `--examples` flag prints a curated invocation block and exits. Pairs with `--output json` (or `--json`) so structured-output consumers can fetch the block without parsing full `--help`.
- Top-level `--color auto|always|never` (env `AGENTNATIVE_COLOR`) wraps text-mode status prefixes in ANSI styling, honoring NO_COLOR and TTY detection.
- Top-level `--raw` emits one `id<TAB>status` line per check with no headers, summary, or badge hint. Pipe-friendly for `grep`/`awk` workflows.
- Per-subcommand `Examples:` blocks in `--help` for `audit`, `emit`, `skill`.
- `anc skill install --all` and `anc skill update [host|--all]` iterate every known host in one invocation. Update guards against operating on non-bundle directories via a `SKILL.md` marker file.
- `audit` accepted as a community-standard verb in the p6-standard-names check (alongside `npm audit`, `cargo audit`, etc.).
- `scripts/sync-spec.sh` now accepts `--ref <git-ref>` (or `SPEC_REF` env var) to vendor `agentnative-spec` from an explicit branch, tag, or commit SHA. Default behavior unchanged: resolves the latest `v*` tag. by @brettdavies in [#59](https://github.com/brettdavies/agentnative-cli/pull/59)
- The resolved short SHA prints every run regardless of ref type, so consumer PRs can record the exact pin in their body.
- `scripts/hooks/pre-push` now runs `shellcheck --severity=warning` against every tracked `*.sh` plus everything under `scripts/hooks/` (so the hook itself is linted). Uses `git ls-files` so vendored / `.gitignore`d scripts are excluded. Skips with a one-line note if `shellcheck` is not installed, matching the existing `cargo deny` pattern. by @brettdavies in [#60](https://github.com/brettdavies/agentnative-cli/pull/60)
- New `opt_out` and `n_a` scorecard statuses surface in `anc audit --output json` (`status` field on each row and matching counters in `summary`). `opt_out` marks deliberate non-adoption (tool ships no `--output` flag, no `AGENTS.md` bundle); `n_a` marks a conditional requirement whose antecedent is unmet. Pre-0.6 consumers treat both as unknown and feature-detect. by @brettdavies in [#62](https://github.com/brettdavies/agentnative-cli/pull/62)
- Each entry in `results[]` now carries a `tier` field (`must` / `should` / `may`, or `null` for rows not in the registry) and a `check_id` field naming the probe that produced the row.
- `anc emit schema` returns the schema 0.6 contract (`$id: https://anc.dev/scorecard-v0.6.schema.json`) with the new status enum values, summary counters, and per-row fields.
- `RELEASES.md` gains a `### Dev-direct exception` subsection under Daily development, mirroring the spec's same insertion point and content. Names the two path categories (engineering docs and prose-check stack) that may be committed directly to `dev` without a feature branch. by @brettdavies in [#69](https://github.com/brettdavies/agentnative-cli/pull/69)
- `RELEASES-PREFLIGHT.md` gains a "Release mechanics sanity" item that runs the same guarded-path leak check `RELEASES.md` step 4 runs, so operators catch leaks before the release PR opens. Points at the new `RELEASES.md` § Cherry-pick conflicts on guarded paths subsection for resolution.

### Changed

- Vendored spec bump: `src/principles/spec/principles/p3-progressive-help-discovery.md` carries the two new `p3-must-version` and `p3-should-version-short` requirements (universal applicability). `REQUIREMENTS.len()` 57 -> 59; MUST count 27 -> 28; SHOULD count 20 -> 21; MAY count unchanged at 10. by @brettdavies in [#55](https://github.com/brettdavies/agentnative-cli/pull/55)
- Coverage matrix regenerated: `docs/coverage-matrix.md` and `coverage/matrix.json` reflect 59 requirement rows and the new verifier links.
- Coverage matrix regenerated: `docs/coverage-matrix.md` and `coverage/matrix.json` reflect 6 new verifier links across P1, P3, P6, and P7 requirement rows. by @brettdavies in [#56](https://github.com/brettdavies/agentnative-cli/pull/56)
- BREAKING: `anc check` renamed to `anc audit`; `anc generate` renamed to `anc emit`; `anc schema` removed and folded under `anc emit schema`. The implicit-default-subcommand injection now writes `audit`. Update scripts and CI invocations. by @brettdavies in [#58](https://github.com/brettdavies/agentnative-cli/pull/58)
- Top-level `--help` now renders an extended description (`long_about`) with paired text + JSON example invocations; `-h` still shows the concise summary.
- `STANDARD_VERBS` in p6-standard-names is now alphabetized within and across subgroups for review-friendliness; doc-comment notes the invariant.
- `src/project.rs` stderr warnings now reference `anc audit src/` instead of `anc check src/` when the file-walk hits depth or count limits.
- `scripts/sync-spec.sh` transport refactored from `git clone` to `gh api`. Reduces the shallow-vs-full clone distinction, makes ref resolution uniform across tag / branch / SHA, and removes the need for a local clone except as an offline fallback. by @brettdavies in [#59](https://github.com/brettdavies/agentnative-cli/pull/59)
- `scripts/SYNCS.md` documents the new flag, the `gh api` transport, the local-checkout fallback, and the convention of recording the resolved SHA in any consumer PR body.
- `anc audit --output json` emits one result entry per requirement-row instead of one per `check_id`. A probe like `p3-version` (covers `p3-must-version` and `p3-should-version-short`) now produces two distinct entries, each tier-stamped, so downstream scoring layers no longer need a coverage-matrix join to attribute a probe's outcome to a specific RFC 2119 level. by @brettdavies in [#62](https://github.com/brettdavies/agentnative-cli/pull/62)
- Conditional requirement rows whose antecedent collapses to `opt_out` or `n_a` are propagated to `n_a` in `results[]`; rows whose antecedent is `skip` or `error` inherit the indeterminacy. The propagated evidence string names the antecedent check id so the chain is legible from the JSON alone.
- The badge denominator excludes `opt_out` (transitional) and excludes `n_a` from both sides, matching the plan's posture that no formula is provably fair until the input shape is disambiguated.
- `anc audit` text mode renders `OPT` and `N/A` status badges alongside the existing five, and the summary line reports all seven counters.
- `p8-bundle-exists` emits `opt_out` when no top-level `AGENTS.md` or `SKILL.md` is found (a malformed bundle still emits `warn`); `p2-json-output` emits `opt_out` when no `--output` or `--format` flag is detected at top level or in any subcommand.
- The vendored `agentnative-spec` tree updates to `dev` commit `b4f4d02` (PR brettdavies/agentnative#34). Five rows in `p2` and `p8` migrate to the new `applicability.kind: conditional` / `antecedent.check_id` shape; the remaining 18 legacy `applicability.if: <prose>` rows stay as-is until each prerequisite grows a machine-readable check id.
- `anc audit` (text mode) now reports the same requirement rows as `--output json`: requirement-row ids (`p2-must-schema-print`) instead of probe ids, with the requirement tier (`must`/`should`/`may`) shown on each row. by @brettdavies in [#63](https://github.com/brettdavies/agentnative-cli/pull/63)
- The process exit code now reflects the per-row result set in both output modes. A requirement that collapses to `n_a` because its conditional prerequisite is `opt_out` no longer forces a non-zero exit; only a live `Fail`/`Error` exits `2` and a live `Warn` exits `1`.
- The leaderboard score now reflects shipped-binary behavior only: source- and project-layer checks no longer affect `score_pct` or badge eligibility. by @brettdavies in [#64](https://github.com/brettdavies/agentnative-cli/pull/64)
- `score_pct` is now credit-weighted: `warn` earns half credit and `opt_out` counts against the score, replacing the prior pass-only ratio.
- Lower the agent-native badge eligibility floor from 80% to 70%.
- Rename the `check_id` field to `audit_id` in `anc audit --output json` scorecards and in `coverage/matrix.json`. Scorecard `schema_version` goes 0.6 → 0.7 and its JSON Schema `$id` becomes `scorecard-v0.7`; the coverage matrix keeps `schema_version` 1.0 (unreleased). Consumers pinning `check_id` must read `audit_id`. by @brettdavies in [#65](https://github.com/brettdavies/agentnative-cli/pull/65)
- CLI help and output now describe the work as "audits" (for example, "Run only behavioral audits") to match the `anc audit` verb.
- Scorecard `spec_version` now reports `"0.5.0"` (vendored agentnative-spec bumped 0.4.0 → 0.5.0). by @brettdavies in [#66](https://github.com/brettdavies/agentnative-cli/pull/66)
- Tightened prose across all 11 tracked markdown docs in the repo plus historical sections of `CHANGELOG.md`. Each occurrence of a recurring punctuation pattern was replaced with the alternative best matching the local context (colon, semicolon, period, comma, or a small rewording). by @brettdavies in [#68](https://github.com/brettdavies/agentnative-cli/pull/68)
- `anc emit coverage-matrix` writes the trailer as `<!-- Generated by `anc emit coverage-matrix`; do not edit by hand -->`; the `--check` failure message in `src/main.rs` uses the same form.
- `styles/brand/README.md` regenerated against tightened `styles/brand/*.yml` rule sources and updated `scripts/generate-pack-readme.mjs` trailer so the drift check stays clean on future regenerations.
- `.github/workflows/guard-main-docs.yml`: pass `extra_paths: 'styles/,.vale.ini,scripts/prose-check.sh'` to the reusable guard workflow. Future PRs to `main` that add or modify those paths fail the check. Mirrors the path values used by `agentnative-spec`. by @brettdavies in [#69](https://github.com/brettdavies/agentnative-cli/pull/69)
- `BRAND.md`: refreshed verbatim from `agentnative-spec` to pick up the "narrative is authoritative for both the why and the what" reframing and the `(dev-only)` annotation on the Vale-rule-pack column of the Channel-artifacts table. As a vendored mirror, BRAND.md should match the spec word for word.
- `PRODUCT.md`: Inheritance and Register sections retune to "authoritative voice contract" framing; explicitly names the rule pack as dev-only tooling that does not ship to `main`. Removes the dead `styles/brand/README.md` / `styles/brand/*.yml` / `styles/config/vocabularies/cli/` links.
- `AGENTS.md`: rewrites the "Voice and prose rules" section to drop the `scripts/prose-check.sh` invocation example and the rule-pack vendoring prose; mirrors the spec's AGENTS.md voice-contract paragraph.
- `scripts/SYNCS.md`: drops the `sync-prose-tooling.sh` row from the upstream sync table, the matching mermaid arrow, and the Reference section entry.
- `RELEASES.md`: prose-scrubbing intro no longer promises a future vendoring; explicitly names the spec checkout as the Vale config source.
- `CLAUDE.md`: § "Scorecard v0.5 Fields" renamed to § "Scorecard JSON fields"; the cross-link in `RELEASES-PREFLIGHT.md` updates to match.
- `coverage/matrix.json` `schema_version` is now `"0.1"` (was `"1.0"`). The shape evolves additively until first public release locks it; consumers should feature-detect new fields rather than pin to an exact value. by @brettdavies in [#71](https://github.com/brettdavies/agentnative-cli/pull/71)
- `p6-should-consistent-naming` heuristic now recognizes hierarchical noun-verb subcommand patterns. Top-level verbs combined with noun-grouped verbs (the standard `git`, `gh`, `kubectl`, `docker`, `npm`, `cargo`, `anc` shape) Pass; only genuine inconsistency at the second level (a non-verb subcommand whose children include both verbs and non-verbs) Warns. The audit probes one level deeper per non-verb top-level subcommand via the existing cached `BinaryRunner` infrastructure.
 by @brettdavies in [#73](https://github.com/brettdavies/agentnative-cli/pull/73)
- `emit` added to the audit's `COMMON_VERBS` list so it is classified directly as a top-level verb action.
- Warn evidence now names every offending subcommand by name so the operator can target the fix.

### Fixed

- Error output under `--output json` / `--json` now emits a JSON envelope to stderr with `error`, `kind`, and `message` fields instead of clap's plain-text rendering, so agents pinned to JSON can parse failures with one shape. by @brettdavies in [#58](https://github.com/brettdavies/agentnative-cli/pull/58)
- `--help --output json` and `--version --output json` emit JSON envelopes so structured-output consumers can probe help and version without a separate text parser.
- `--examples` is no longer `exclusive = true`, so `anc --examples --output json` now produces the JSON envelope it always claimed to support (was failing with `argument-conflict`).
- `EXAMPLES_BLOCK` content (printed by `anc --examples`) updated to use current subcommand names (was still showing `anc check`, `anc generate`, `anc schema`).
- p2-schema-print check now walks one level into top-level subcommand help to discover `schema` exposed as a nested verb (e.g., `anc emit schema`), matching how an agent walks `--help` chains. Benefits every CLI checked by anc, not just anc itself.
- `scorecard::audience::tests::duplicate_signal_in_results_trips_debug_assert` is gated on `#[cfg(debug_assertions)]` so it runs only where `debug_assert!` actually fires (previously failed silently under `cargo test --release`).
- Embedded `schema/scorecard.schema.json` description fields updated to reference `anc audit` rather than `anc check`.
- Removed dead `spec_ref` variable in `scripts/sync-spec.sh` (SC2034). Declared during the `--ref` refactor in #59 but never read; the actual code uses the `SPEC_REF` env var directly. by @brettdavies in [#60](https://github.com/brettdavies/agentnative-cli/pull/60)
- The spec parser now rejects three malformed inputs that previously fell through silently: `antecedent.check_id` containing only whitespace, an applicability block carrying both legacy `if:` and new `kind:` (the legacy branch only fired for single-key maps, so the prose was being dropped on the floor), and any key inside `antecedent` other than `check_id` (compound antecedents are deferred to v2 of the schema per the plan's Sub-decision 2b). by @brettdavies in [#62](https://github.com/brettdavies/agentnative-cli/pull/62)
- Text mode now renders `[N/A ]` (with antecedent evidence) for conditional requirements whose prerequisite was opted out, instead of showing a misleading `[FAIL]` on the probe id. Text row count and badge score now match `--output json`. by @brettdavies in [#63](https://github.com/brettdavies/agentnative-cli/pull/63)
- `scripts/generate-changelog.sh` now refuses to prepend a duplicate `[X.Y.Z]` section when one already exists in `CHANGELOG.md`. Re-running the script with an already-published tag previously emitted a second copy of the same section and an empty `vX.Y.Z...vX.Y.Z` compare link. by @brettdavies in [#68](https://github.com/brettdavies/agentnative-cli/pull/68)

### Documentation

- Update `tests/build_parser.rs` and `src/principles/registry.rs` test counters to match the new 59-requirement registry. by @brettdavies in [#55](https://github.com/brettdavies/agentnative-cli/pull/55)
- `schema/scorecard.schema.json` regenerates against the 0.6 contract: new enum values, new required counters, `tier` and `check_id` on `CheckResultView`, and a refreshed `examples[0]` block. by @brettdavies in [#62](https://github.com/brettdavies/agentnative-cli/pull/62)
- `coverage/matrix.json` and `docs/coverage-matrix.md` regenerate against the new conditional applicability shape. Conditional rows surface with `applicability.antecedent.check_id` populated; legacy rows continue to emit `applicability.condition: "<prose>"`.
- `RELEASES.md` gains a "Cherry-pick conflicts on guarded paths" subsection documenting the `git update-index --remove` plus `gio trash` resolution pattern for modify/delete and rename/delete conflicts on `docs/plans/`, `docs/brainstorms/`, and `docs/ideation/` paths during release cherry-picks. Standard `git rm` is denied by repo policy; the plumbing form is the supported alternative. by @brettdavies in [#68](https://github.com/brettdavies/agentnative-cli/pull/68)
- `CLAUDE.md` § Coverage Matrix Artifact Lifecycle: updates the documented `schema_version` value and notes the pre-release-shape convention. by @brettdavies in [#71](https://github.com/brettdavies/agentnative-cli/pull/71)

**Full Changelog**: [v0.4.0...v0.5.0](https://github.com/brettdavies/agentnative-cli/compare/v0.4.0...v0.5.0)

## [0.4.0] - 2026-05-21

### Added

- Add P1 secret-handling check (`p1-must-secret-non-leaky-path`): scans target CLIs' `--help` for secret-bearing flag
  families (`--token`, `--password`, `--api-key`, `--secret`, `--auth`, `--credential`) and verifies each has either a
  `--*-file` companion or stdin path advertised. Vacuous Pass when no secret-bearing flag is detected. by @brettdavies
  in [#50](https://github.com/brettdavies/agentnative-cli/pull/50)
- Add P2 schema trio (`p2-must-schema-print`, `p2-should-schema-file`, `p2-should-json-aliases`): runtime-discoverable
  output schema via `schema` subcommand or `--schema` flag, file-export of schemas (`schema/*.json`, `*.schema.json` at
  repo root), and `--json` / `--jsonl` short aliases for `--output`.
- Add P4 closed-set rejection check (`p4-should-enumerate-valid-set`, Rust + Python): detects clap `ValueEnum`,
  `PossibleValuesParser`, `value_parser!`, and Python `argparse.choices=` / `click.Choice()`.
- Add P6 lifecycle and naming checks (`p6-must-sigterm`, Rust + Python; `p6-may-standard-names`): SIGTERM-handler
  detection across `signal_hook`, `tokio::signal::unix`, `signal.signal`, and `loop.add_signal_handler`;
  community-standard-verb allow-list applied to top-level subcommands.
- Add P8 skill-bundle suite (`p8-should-bundle-exists`, `p8-must-bundle-install`, `p8-may-install-all`,
  `p8-may-bundle-update`): repo-root detection of `AGENTS.md` / `SKILL.md` with YAML frontmatter, plus help-surface
  probes for `skill install`, `skill install --all`, and `skill update` / `skill upgrade`. Brand-new principle in the
  registry.
- New `PRODUCT.md` at repo root codifies linter-channel voice: second-person imperative register, three-part error shape
  (what failed, why, what to do), no marketing voice in CLI surface. Inherits universal rules from vendored `BRAND.md`.
  by @brettdavies in [#52](https://github.com/brettdavies/agentnative-cli/pull/52)
- New `CONTRIBUTING.md` documents the three-tier intake (signal / proposal / code), routes principle-level discussion to
  the spec repo, and names the dev-setup gates.
- New `add-tool-to-registry` issue template for proposing CLI tools to the anc100 registry.
- Add `anc schema` top-level subcommand. Prints the embedded JSON Schema (draft 2020-12) describing the shape of `anc
  check --output json` scorecards. Closes the `p2-must-schema-print` FAIL surfaced by self-check. by @brettdavies in
  [#54](https://github.com/brettdavies/agentnative-cli/pull/54)
- Add `schema/scorecard.schema.json` committed at the repo root and embedded into the binary via `include_str!`.
  Hand-written coverage of the 0.5 shape (Scorecard plus ToolInfo, AncInfo, RunInfo, PlatformInfo, TargetInfo,
  BadgeInfo, LevelCounts, CoverageSummary, Summary, CheckResultView). Closes the `p2-should-schema-file` WARN.
- Add YAML frontmatter to `AGENTS.md` naming the tool, binary, description, homepage, and repository so agent runtimes
  can index the bundle. Closes the `p8-should-bundle-exists` WARN.

### Changed

- Bump CLI from 0.3.1 to 0.4.0 (MINOR; meaningful coverage growth across five principles, including a brand-new
  principle). by @brettdavies in [#50](https://github.com/brettdavies/agentnative-cli/pull/50)
- Binary discovery in `src/project.rs::discover_rust_binaries` now picks the newer of `target/release/<bin>` and
  `target/debug/<bin>` by mtime when both exist. Ties and metadata failures fall back to debug (matches cargo's dev-flow
  default). CI scenarios where only one profile is built are unchanged. by @brettdavies in
  [#51](https://github.com/brettdavies/agentnative-cli/pull/51)
- `RELEASES.md` slims to operational runbook (95 lines); rationale moves to companion `RELEASES-RATIONALE.md` (243
  lines). Each runbook section ends with a section-pointer at the rationale. by @brettdavies in
  [#52](https://github.com/brettdavies/agentnative-cli/pull/52)
- Issue-template config adds `agentnative-skill` as a fourth cross-repo destination; renames "CLI grading" to "grading
  findings" to match spec-repo terminology.
- `derive_tool_name` now follows the four-tier fallback chain `command_name -> binary basename -> manifest package name
  -> directory basename`. The old shape returned the project directory basename, producing 404-bound badge URLs for any
  tool whose registry slug differed from its directory name. `anc check .` now emits `badge_url:
  https://anc.dev/badge/anc.svg` (HTTP 200, matches the site's `registry.yaml`). by @brettdavies in
  [#54](https://github.com/brettdavies/agentnative-cli/pull/54)
- `matches_principle` gains the `(CheckGroup::P8, 8)` arm. Pre-fix, `--principle 8` silently filtered out every P8 check
  because the match table predated the new principle.
- README refreshed for v0.4.0: principle count 7 -> 8 with a P8 row, "Example Output" rewritten against the current
  44-check self-check (P2 schema, P6 standard-names + SIGTERM, P8 bundle results), "Three Check Layers" lists Python
  alongside Rust under Source, JSON sample dropped the stale `anc.commit` field. README em-dash density scrubbed from
  20.5/1000 to 0/1000.
- README "Reporting issues" section folded into "Contributing" as a three-tier intake (signal / proposal / code) that
  points at the shipped `CONTRIBUTING.md` for the full breakdown. Cross-repo routing preserved.

### Documentation

- Document prose-scrubbing runbook in `RELEASES.md` for release-flow artifacts (PR bodies, `CHANGELOG.md`, release-PR
  bodies) using Vale + LanguageTool + unslop. by @brettdavies in
  [#50](https://github.com/brettdavies/agentnative-cli/pull/50)
- Add `## PR body` section to `RELEASES.md` codifying what belongs in PR bodies (NEW user-facing substance, six required
  template sections) and what does not (workflow recap, triple-diff output, pre-push gate results, CI status, AI
  attribution).
- Add Dogfooding Safety rule 3 to `CLAUDE.md` describing the mtime-based selection, with a `NEVER` directive against
  reverting to the always-prefer-release shape. by @brettdavies in
  [#51](https://github.com/brettdavies/agentnative-cli/pull/51)
- `AGENTS.md` gains a "Voice and prose rules" section pointing at `PRODUCT.md` for the linter-channel register and
  `scripts/prose-check.sh` for the local gate. by @brettdavies in
  [#52](https://github.com/brettdavies/agentnative-cli/pull/52)
- `scripts/SYNCS.md` documents the new `sync-prose-tooling.sh` row and the consumer-owned status of
  `scripts/prose-check.sh`.
- Update `--principle <PRINCIPLE>` doc from `(1-7)` to `(1-8)` in both README and `src/cli.rs`. by @brettdavies in
  [#54](https://github.com/brettdavies/agentnative-cli/pull/54)

**Full Changelog**: [v0.3.1...v0.4.0](https://github.com/brettdavies/agentnative-cli/compare/v0.3.1...v0.4.0)

## [0.3.1] - 2026-05-04

### Added

- Ship `x86_64-` and `aarch64-unknown-linux-musl` static binaries on every release. Statically linked against musl libc,
  so they run on Alpine and other musl-libc-host distros without glibc, and on every glibc distro too. by @brettdavies
  in [#48](https://github.com/brettdavies/agentnative-cli/pull/48)

### Documentation

- Document the `cliff.toml` chore-skip footgun and the "CHANGELOG is generated, never hand-written" rule in
  `RELEASES.md` under `Releasing dev to main`. Adds a new review step (renumbered to 9) and tightens the existing "PRs
  and changelog generation" section. by @brettdavies in [#48](https://github.com/brettdavies/agentnative-cli/pull/48)

**Full Changelog**: [v0.3.0...v0.3.1](https://github.com/brettdavies/agentnative-cli/compare/v0.3.0...v0.3.1)

## [0.3.0] - 2026-05-01

### Added

- Add four scorecard metadata blocks (`tool`, `anc`, `run`, `target`) to `--output json`: identifies the scored
  tool/version, the `anc` build that produced the scorecard, the user-typed invocation with timestamp and duration, and
  the resolved target (project / binary / command). by @brettdavies in
  [#34](https://github.com/brettdavies/agentnative-cli/pull/34)
- Add `time = "=0.3.47"` dependency for RFC 3339 timestamps in `run.started_at`.
- Add `anc skill install <host>` subcommand to install the
  [`agentnative-skill`](https://github.com/brettdavies/agentnative-skill) bundle into a host's canonical skills
  directory. Six hosts: `claude_code`, `codex`, `cursor`, `factory`, `kiro`, `opencode`. by @brettdavies in
  [#35](https://github.com/brettdavies/agentnative-cli/pull/35)
- Add `--dry-run` flag (P5): prints the resolved `git clone` command without spawning. Captures cleanly via `eval $(anc
  skill install --dry-run <host>)`.
- Add `--output {text,json}` flag (P2): JSON envelope is uniform across success and error and across dry-run / live
  install. Typed `reason` on error (`destination-not-empty`, `destination-is-file`, `home-not-set`, `git-not-found`,
  `git-clone-failed`).
- `--output text` now appends an agent-native badge embed hint after the summary line when the tool clears the 80%
  eligibility floor. Below the floor, nothing badge-related is printed (the convention's "do not nag" rule). by
  @brettdavies in [#36](https://github.com/brettdavies/agentnative-cli/pull/36)
- `--output json` scorecard now includes a `badge` block (`eligible`, `score_pct`, `embed_markdown`, `scorecard_url`,
  `badge_url`, `convention_url`). `embed_markdown` is `null` below the floor; `scorecard_url` / `badge_url` are
  populated whenever a tool slug exists, since the site renders an SVG for every scored tool.
- `scripts/sync-dev-after-release.sh`: backports `Cargo.toml` `[package].version`, `Cargo.lock`, and `CHANGELOG.md` from
  `main` to `dev` after a release tag publishes. Surgical (preserves dev's other Cargo.toml lines), idempotent (re-runs
  are a no-op when dev is already in sync), and signed via the operator's normal commit signing, which satisfies
  `protect-dev`'s `required_signatures` ruleset without needing a CI bot identity. by @brettdavies in
  [#37](https://github.com/brettdavies/agentnative-cli/pull/37)

### Changed

- Vendoring now always tracks the latest published spec tag; `SPEC_REF` env override removed. Run `bash
  scripts/sync-spec.sh` to refresh; no environment configuration required. by @brettdavies in
  [#33](https://github.com/brettdavies/agentnative-cli/pull/33)
- Bump scorecard `schema_version` from `"0.3"` to `"0.4"` (additive within the documented `0.x` policy; older consumers
  feature-detect). by @brettdavies in [#34](https://github.com/brettdavies/agentnative-cli/pull/34)
- Bump `rust-version` from `1.87` to `1.88` (let-chain stabilization).
- Bumped scorecard `schema_version` from `"0.4"` to `"0.5"`. Pre-`0.5` consumers feature-detect the new `badge` key and
  continue to work. by @brettdavies in [#36](https://github.com/brettdavies/agentnative-cli/pull/36)
- `p7-naked-println` source check now exempts `build.rs` at any crate root. Cargo build scripts use
  `println!("cargo:…")` directives by protocol; flagging them produces noise without an alternative API. Misnamed
  `src/build.rs` or `tests/build.rs` files stay flagged. by @brettdavies in
  [#38](https://github.com/brettdavies/agentnative-cli/pull/38)
- README refreshed for current state: schema 0.5 with `badge` block, `--audit-profile <CATEGORY>` documented under CLI
  Reference, `target.path` documented as basename-only (PII-safe), refreshed Example Output to match the live 33-check
  dogfood and the post-summary badge embed hint. by @brettdavies in
  [#40](https://github.com/brettdavies/agentnative-cli/pull/40)
- `--output json` scorecard `anc` block no longer includes a `commit` field. `anc.version` (the crate version pin)
  remains as the build identity. Removed because the per-build Git SHA capture made cached builds fragile (stale SHAs
  across local commits) without solving any consumer-facing problem; `anc.version` already identifies the released
  binary unambiguously, and pre-launch no public consumer of `anc.commit` exists. by @brettdavies in
  [#47](https://github.com/brettdavies/agentnative-cli/pull/47)

### Fixed

- Eliminated four `.unwrap()` calls on infallible operations across `src/skill_install.rs` and `build.rs`. Replaced with
  `.expect("…")` naming the upstream contract that guarantees `Some`/`Ok`. No behavior change: these were already
  infallible; the `expect` messages document why. by @brettdavies in
  [#38](https://github.com/brettdavies/agentnative-cli/pull/38)
- `target.path` in `anc check --output json` now emits the basename of the resolved target instead of the canonicalized
  absolute path, eliminating a home-directory / username PII leak that flowed into committed scorecards, badge URLs, and
  agent-posted artifacts. Project mode emits the directory name (e.g. `"agentnative-cli"`); binary mode emits the file
  name (e.g. `"anc"`); command mode unchanged at `null`. No schema bump: value semantics changed, schema shape did not.
  by @brettdavies in [#39](https://github.com/brettdavies/agentnative-cli/pull/39)
- Corrected cross-repo URLs in `.github/ISSUE_TEMPLATE/` so contact links and agent-filing instructions point at the
  right repos. Spec repo references switched from `agentnative-cli` to `agentnative`; site repo references switched from
  `agentnative-cli-site` to `agentnative-site`; the `agentnative-cli-cli` double-suffix typo in agent gh-search guidance
  was corrected to `agentnative-cli`. Affects `config.yml`, `false-positive.yml`, `feature-request.yml`,
  `scoring-bug.yml`. by @brettdavies in [#42](https://github.com/brettdavies/agentnative-cli/pull/42)

### Documentation

- `AGENTS.md` and `src/principles/spec/README.md` updated to reflect the simpler vendor flow. by @brettdavies in
  [#33](https://github.com/brettdavies/agentnative-cli/pull/33)
- Document the four new top-level objects in README.md, AGENTS.md, and CLAUDE.md, including the publishing-PII review
  reminder for `run.invocation` and `target.path`. by @brettdavies in
  [#34](https://github.com/brettdavies/agentnative-cli/pull/34)
- Add `## Install the skill` section to README with one-line examples per host and the manual `git clone` fallback for
  hosts not yet in the binary's map. by @brettdavies in [#35](https://github.com/brettdavies/agentnative-cli/pull/35)
- `RELEASES.md` § "After publish: sync ``dev`` with the release" documents the backport step, supersedes the prior
  "never back-merged" rule for these three specific files, and points operators at the script. by @brettdavies in
  [#37](https://github.com/brettdavies/agentnative-cli/pull/37)
- Add the `[![agent-native](https://anc.dev/badge/anc.svg)](https://anc.dev/score/anc)` badge plus crates.io and license
  shields at the top of `README.md`. by @brettdavies in [#40](https://github.com/brettdavies/agentnative-cli/pull/40)
- Trim `.github/ISSUE_TEMPLATE/` to `false-positive`, `feature-request`, `scoring-bug`, plus a new `00-blank.yml` that
  lets a Blank issue option sit first in the chooser ahead of the structured forms. Spec-side templates
  (`pressure-test`, `grade-a-cli`, `spec-question`) were duplicates of the spec repo's set from before the rename; they
  belong on `brettdavies/agentnative` only, and `config.yml` already redirects there.
- Add `scripts/SYNCS.md`: cross-repo sync map covering every spec/skill/coverage/release data flow with mechanism,
  payload, trigger, and drift check per edge. Includes a flowchart of inbound/outbound edges, a release-pipeline
  sequence diagram, and a cadence summary table reducing the system to "automatic vs manual" per sync point. by
  @brettdavies in [#41](https://github.com/brettdavies/agentnative-cli/pull/41)
- `RELEASES.md` § "Releasing dev to main" step 4 replaced with a triple-diff verification block (A: main→release, B:
  release→dev, C: dev→main) plus a `git cherry HEAD origin/dev` patch-id check. The new flow catches both directions of
  drift before the release tag goes out: guarded paths leaking IN (the original concern) and missed cherry-picks that
  should have shipped (the new concern). Discovered during v0.3.0 prep when an ad-hoc triple-diff caught 4
  `.github/ISSUE_TEMPLATE/*.yml` files that had drifted on `main` since the v0.1.1 squash. by @brettdavies in
  [#45](https://github.com/brettdavies/agentnative-cli/pull/45)
- `RELEASES.md` § "Releasing dev to main" step 4: expanded the `git cherry` patch-id check comment with squash-merge
  triage guidance (three expected noise sources, what a real miss looks like, and a two-command triage recipe).
  Discovered during v0.3.0 prep when the check produced 55 noisy `+` lines that all turned out to be expected; the
  original comment didn't explain that this is normal in a squash-merge workflow. by @brettdavies in
  [#46](https://github.com/brettdavies/agentnative-cli/pull/46)

**Full Changelog**: [v0.2.0...v0.3.0](https://github.com/brettdavies/agentnative-cli/compare/v0.2.0...v0.3.0)

## [0.2.0] - 2026-04-29

### Added

- Vendored `agentnative-spec` snapshot under `src/principles/spec/` with `scripts/sync-spec.sh` for pinned-tag resync
  (extracts via `git show <ref>` so the spec checkout's working tree is not perturbed). by @brettdavies in
  [#29](https://github.com/brettdavies/agentnative-cli/pull/29)
- `spec_version` field in `anc check --output json` scorecard, sourced at build time from vendored
  `src/principles/spec/VERSION`. Pin against this to know which spec contract a scorecard's requirement IDs reference.

### Changed

- `REQUIREMENTS` is now generated at build time from vendored frontmatter; no hand-maintained duplicate. No scoring
  behavior change: pre/post diff verified byte-identical across all 33 check results, summaries, and coverage totals. by
  @brettdavies in [#29](https://github.com/brettdavies/agentnative-cli/pull/29)
- Scorecard `schema_version` reset `1.2` → `0.3`. Pre-launch correction; the schema is at `0.x` while `anc` is
  pre-launch and will lock at `1.0` on first public release. No public consumers exist today.
- All 7 principles flipped from `status: draft` to `status: active` via re-vendor against `agentnative-spec` `v0.3.0`.
  Scorecard `spec_version` now reports `"0.3.0"`. Three SHOULD/MUST requirement summaries reworded for clarity
  (`p4-should-gating-before-network`, `p6-must-sigpipe`, `p6-must-global-flags`); no requirement-ID changes, no count
  changes.

### Documentation

- AGENTS.md "Spec source" section rewritten to describe build-time vendoring and resync cadence (`SPEC_REF` env var
  bumps the vendored tag). by @brettdavies in [#29](https://github.com/brettdavies/agentnative-cli/pull/29)

**Full Changelog**: [v0.1.3...v0.2.0](https://github.com/brettdavies/agentnative-cli/compare/v0.1.3...v0.2.0)

## [0.1.3] - 2026-04-23

### Added

- `audience` field on scorecard JSON now emits a kebab-case label (`agent-optimized` / `mixed` / `human-primary`) when
  all four signal behavioral checks ran, or `null` when any are missing. by @brettdavies in
  [#26](https://github.com/brettdavies/agentnative-cli/pull/26)
- `--audit-profile <category>` flag on `anc check` accepts `human-tui`, `file-traversal`, `posix-utility`, or
  `diagnostic-only`. The applied value echoes as the top-level `audit_profile` field on scorecard JSON, and suppressed
  checks drop out of `coverage_summary.{must,should,may}.verified` so site leaderboards don't overstate per-tool
  coverage under audit profiles.
- `audience_reason` field on scorecard JSON: populated only when `audience` is `null`, with `"suppressed"` (signal check
  masked by `--audit-profile`) or `"insufficient_signal"` (signal check never produced) so consumers can see why the
  classifier withheld a label. by @brettdavies in [#27](https://github.com/brettdavies/agentnative-cli/pull/27)
- `audit_profiles` array in `coverage/matrix.json`: each entry carries `{name, description, suppresses[]}`, letting
  agents and site renderers enumerate the four `--audit-profile` categories and what each one suppresses without
  scraping `--help`.

### Changed

- `p1-env-hints` now recognizes bash-style env-var references (`$FOO` / `TOOL_FOO`) near flag definitions in addition to
  clap `[env: FOO]` annotations. Tools like `ripgrep` and `aider` that document env bindings in free prose now Pass
  instead of Warn. `$PAGER` and uppercase section headers like `DOCKER_CONFIG:` are excluded so tools like `git` / `gh`
  / `man` and pages with structured help output don't produce false positives. by @brettdavies in
  [#26](https://github.com/brettdavies/agentnative-cli/pull/26)
- Suppressed and errored `results[].label` values now show the check's human-readable label (e.g., "Respects NO_COLOR")
  instead of falling back to the check id. by @brettdavies in
  [#27](https://github.com/brettdavies/agentnative-cli/pull/27)

### Documentation

- README.md, AGENTS.md, and CLAUDE.md updated to describe the shipped v0.1.3 scorecard surface: `audience` +
  `audience_reason` + `audit_profile` field semantics, the `--audit-profile` flag with examples, and the
  `audit_profiles` section of `coverage/matrix.json` as the programmatic source for category enumeration. by
  @brettdavies in [#27](https://github.com/brettdavies/agentnative-cli/pull/27)

**Full Changelog**: [v0.1.2...v0.1.3](https://github.com/brettdavies/agentnative-cli/compare/v0.1.2...v0.1.3)

## [0.1.2] - 2026-04-21

### Added

- Add `p1-flag-existence` behavioral check: passes when `--help` advertises a non-interactive gate flag
  (`--no-interactive`, `--batch`, `--headless`, `-y`, `--yes`, `-p`, `--print`, `--no-input`, `--assume-yes`). Skips
  when the target already satisfies P1 via help-on-bare-invocation or stdin-primary. by @brettdavies in
  [#24](https://github.com/brettdavies/agentnative-cli/pull/24)
- Add `p1-env-hints` behavioral check: passes when `--help` exposes clap-style `[env: FOO]` bindings for flags. Emits
  medium confidence; the heuristic covers the canonical but not the only env-binding format.
- Add `p6-no-pager-behavioral` behavioral check: passes when `--no-pager` is advertised in `--help`. Skips when no pager
  signal (`less` / `more` / `$PAGER` / `--pager`) appears. Emits medium confidence.
- Add `confidence` field to every scorecard result (`high` / `medium` / `low`). Additive; v1.1 consumers feature-detect.
- Add `dual_layer` count to the coverage matrix summary so the headline prose surfaces how many covered requirements
  have verifiers in two layers.

### Changed

- Raise required approving review count on `main` branch from 0 to 1. by @brettdavies in
  [#24](https://github.com/brettdavies/agentnative-cli/pull/24)

### Documentation

- Document the \`covers()\` trait method and the coverage-matrix regeneration step in the \"Adding a New Check\" guide.
  by @brettdavies in [#23](https://github.com/brettdavies/agentnative-cli/pull/23)
- Refresh README sample output to match v0.1.1 dogfood behaviour.
- Regenerate `docs/coverage-matrix.md` + `coverage/matrix.json` to pick up the three new behavioral verifiers. by
  @brettdavies in [#24](https://github.com/brettdavies/agentnative-cli/pull/24)

**Full Changelog**: [v0.1.1...v0.1.2](https://github.com/brettdavies/agentnative-cli/compare/v0.1.1...v0.1.2)

## [0.1.1] - 2026-04-20

### Added

- `anc generate coverage-matrix` subcommand (`--out`, `--json-out`, `--check` drift guard). Emits
  `docs/coverage-matrix.md` + `coverage/matrix.json` from the spec registry + each check's declared `covers()`. by
  @brettdavies in [#21](https://github.com/brettdavies/agentnative-cli/pull/21)
- Scorecard JSON v1.1 fields: `schema_version: "1.1"`, `coverage_summary` (`must`/`should`/`may` × `total`/`verified`),
  `audience` (reserved, null until v0.1.3), `audit_profile` (reserved, null until v0.1.3).
- GitHub issue templates for structured reporting: false-positive, scoring-bug, feature-request, grade-a-cli,
  pressure-test, spec-question (+ chooser `config.yml`).

### Changed

- Renamed `p6-tty-detection` → `p1-tty-detection-source` (verifies the P1 SHOULD for TTY detection, not a P6 concern).
  by @brettdavies in [#21](https://github.com/brettdavies/agentnative-cli/pull/21)
- Renamed `p6-env-flags` → `p1-env-flags-source` (verifies the P1 MUST that every flag be settable via env var; lives in
  P1, not P6).
- Repo URL references swept to `brettdavies/agentnative-cli` (renamed from `brettdavies/agentnative`). `Cargo.toml`
  `homepage` now points at `https://anc.dev`.

### Fixed

- P1 applicability gate (`src/checks/behavioral/non_interactive.rs`) now passes when any of help-on-bare-invocation,
  agentic-flag-present, or stdin-as-primary-input is observed. Previously `anc` risked warning itself once
  `p1-flag-existence` lands in v0.1.2. by @brettdavies in [#21](https://github.com/brettdavies/agentnative-cli/pull/21)

**Full Changelog**: [v0.1.0...v0.1.1](https://github.com/brettdavies/agentnative-cli/compare/v0.1.0...v0.1.1)

## [0.1.0] - 2026-04-16

### Added

- Add Check trait, Project struct with automatic language detection, and BinaryRunner with timeout and caching by
  @brettdavies in [#1](https://github.com/brettdavies/agentnative/pull/1)
- Add 8 behavioral checks: help text, version flag, JSON output, bad-args handling, quiet mode, SIGPIPE, non-interactive
  mode, no-color
- Add 3 Rust source checks via ast-grep: unwrap usage, no-color support, global flags
- Add CLI with `check` and `completions` subcommands, text and JSON scorecard output
- Add 30-check agent-readiness scorecard across behavioral, source, and project layers by @brettdavies in
  [#2](https://github.com/brettdavies/agentnative/pull/2)
- Add 13 Rust source checks and 6 project checks
- Add complete README with principles table, examples, and CLI reference
- `--command <name>` flag on `check` resolves a binary from PATH and runs behavioral checks against it. Mutually
  exclusive with the positional path. by @brettdavies in [#12](https://github.com/brettdavies/agentnative/pull/12)
- `value_hint = ValueHint::CommandName` on `--command` so zsh, fish, and elvish completions suggest PATH commands
  instead of file paths. Bash is patched post-generation in `scripts/generate-completions.sh`. by @brettdavies in
  [#13](https://github.com/brettdavies/agentnative/pull/13)
- `after_help` text on `Cli` documenting the implicit default subcommand and the bare-invocation contract directly in
  `anc --help` output.
- Mutual exclusion: `--command` and `--source` now error at parse time instead of silently producing an empty result.
- Add `code-bare-except` Python source check: detects bare `except:` clauses without exception types by @brettdavies in
  [#15](https://github.com/brettdavies/agentnative/pull/15)
- Add `p4-sys-exit` Python source check: detects `sys.exit()` calls outside `if __name__ == "__main__":` guards and
  `__main__.py` files
- Add `p6-no-color` Python source check: detects NO_COLOR env var handling (Warn, not Fail; the behavioral check is the
  primary gate)
- Add language-parameterized source helpers `has_pattern_in()`, `find_pattern_matches_in()`, and
  `has_string_literal_in()` supporting Python and Rust

### Changed

- Change `--quiet`/`-q` to a global flag so it appears in top-level `--help` for agent discoverability by @brettdavies
  in [#6](https://github.com/brettdavies/agentnative/pull/6)
- The installed binary is now `anc`. The crate is still `agentnative`. Homebrew users will get both `anc` and an
  `agentnative` symlink (formula lands in Plan 002). by @brettdavies in
  [#11](https://github.com/brettdavies/agentnative/pull/11)
- `check` is now the default subcommand: `anc .`, `anc -q .`, and `anc --command ripgrep` all work without typing
  `check` explicitly. Bare `anc` (no arguments) still prints help and exits 2. by @brettdavies in
  [#12](https://github.com/brettdavies/agentnative/pull/12)
- `anc -q` / `anc --quiet` (top-level flag without subcommand) now prints help and exits 2 instead of panicking via
  `unreachable!()` (pre-existing bug). by @brettdavies in [#13](https://github.com/brettdavies/agentnative/pull/13)
- `anc help` and `anc help check` now work. Clap's auto-generated `help` subcommand was missing from our
  known-subcommand set and got misclassified as a path.
- `anc --command <NAME>` where NAME collides with a subcommand name (e.g. `anc --command check`) now resolves NAME as a
  binary on PATH instead of producing a confusing clap error.
- `anc --command rg` and `anc --output json --source` (no positional argument) now work. The pre-parser detects
  subcommand-scoped flags and injects `check` accordingly.
- `anc -- .` (POSIX double-dash separator) now runs check against `.` instead of producing undefined behavior.

### Fixed

- Fix recursive fork bomb when dogfooding `agentnative check .` against itself by @brettdavies in
  [#7](https://github.com/brettdavies/agentnative/pull/7)
- Fix false positive: `sys.exit()` in `__main__.py` (Python entry point) no longer flagged by @brettdavies in
  [#15](https://github.com/brettdavies/agentnative/pull/15)
- Fix `is_main_guard`: now handles inline comments, parenthesized guards, no-space operators, and reversed operand order
  (e.g. `if "__main__" == __name__:`)
- Fix `is_bare_except`: restrict parsing to first line of node text (prevents false negatives on error-recovery nodes)
- Fix `__main__.py` skip to check filename component, not path suffix (prevents false skips on files like
  `my__main__.py`)
- Fix TOCTOU gap in `parsed_files` lazy initialization (replaced `RefCell` with `OnceLock`)
- Remove dead `except*` branch from bare-except detection (PEP 654 makes bare `except*:` a syntax error)

### Documentation

- Add `RELEASES.md` documenting the dev/main/release/* workflow and the Rust release pipeline (crates.io, GitHub
  Releases, Homebrew dispatch). by @brettdavies in [#11](https://github.com/brettdavies/agentnative/pull/11)
- README install section now lists all five distribution channels (Homebrew, cargo install, cargo binstall, GitHub
  Releases, from source) and all five shell completions with canonical auto-loaded paths.
- README and AGENTS.md updated to lead with the new ergonomics and document the `[PATH]` / `--command` mutual exclusion.
  by @brettdavies in [#12](https://github.com/brettdavies/agentnative/pull/12)
- README and AGENTS.md exit-code tables clarify that exit 2 is overloaded (failures, errors, and usage errors all share
  it). Suggest parsing stderr (`Usage:` text) to distinguish. by @brettdavies in
  [#13](https://github.com/brettdavies/agentnative/pull/13)
