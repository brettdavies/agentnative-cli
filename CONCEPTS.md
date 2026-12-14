# Concepts

> Shared domain vocabulary for this project: entities, named processes, and status concepts with project-specific
> meaning. Seeded with core domain vocabulary, then accretes as ce-compound and ce-compound-refresh process learnings;
> direct edits are fine. Glossary only, not a spec or catch-all.

## Audits

### Requirement

One MUST, SHOULD, or MAY statement from the agent-native spec's principles, identified by a stable id. Audits gather
evidence for requirements: each audit reports a status for each requirement it covers, so a requirement can have several
scorecard rows or none. A requirement's MUST, SHOULD, or MAY goes by two names: the registry and the coverage matrix
call it its level, and a scorecard result row and the spec's `principles/scoring.md` call it its tier.

### Applicability

Whether a Requirement binds a given target. A universal requirement applies to every CLI; a conditional one applies only
under a stated condition, such as the CLI having subcommands. anc never grades on the condition's wording: the audits
that cover the requirement check the condition themselves, and the wording is there for readers.

A conditional requirement may also name an antecedent audit. When the antecedent finds the behavior absent or declined,
the requirement's row is not applicable; when the antecedent could not be measured or errored, the row takes that status
too; otherwise the row keeps the status its own audit gave it.

### Coverage matrix

The published table of every Requirement with its level, its Applicability, and the audits that evidence it, so a reader
can see which requirements anc verifies and which no audit covers. It is generated from the spec's text and each audit's
declared coverage, and a drift check fails when the published copy disagrees with either.

### Scorecard

The structured report one anc run produces for a target: result rows with their status and evidence, totals, and a
description of the tool, the run, and the target. A row is one Requirement's row, except a row from an Audit that covers
none, which is keyed by that Audit's id. The scorecard's shape evolves additively, and consumers detect newer fields
rather than assume them.

The run description records when and how the scorecard was produced, so two scorecards of the same target always differ
in those fields even when every result row is identical.

### Audit

One check anc runs against a target CLI that reports a status with evidence. Most audits prove one or more Requirements;
a few cover none, and each of those reports one row of its own with no tier. Every audit belongs to exactly one layer: a
Behavioral audit, a Source audit, or a Project audit.

### Behavioral audit

An audit that runs the target's built binary and judges what it observably does, such as its help text, exit codes, and
flags, so it applies to a CLI written in any language.

### Option definition

A line in a tool's `--help` that declares one or more flag names, such as `-q, --quiet  Suppress output`,
`-V/--version`, or `--version (-V)`. A behavioral audit counts a flag only when an option definition declares it; a flag
named only in a usage line or in prose does not count, and the row's evidence says so. A single letter counts for a
meaning, such as `-q` for quiet, only when its definition also declares the long name or its description names that
meaning. The README's "How behavioral audits read `--help`" section lists the layouts anc reads.

### Source audit

An audit that reads a project's source files for code patterns, without running the binary, for the languages anc can
parse.

Each source file is parsed once per run, and every source audit that applies reads that one parse. Evidence an audit
gathers across several files is listed in file path order, so the same input produces the same output on every run and
at every thread count.

### Project audit

An audit that inspects a project's files and manifests, such as whether a file exists or what a manifest declares,
rather than its source code or its binary.

### Audit profile

A declared kind of tool, such as a TUI, a file-traversal utility, a POSIX utility, or a diagnostic tool, under which
some Requirements do not apply. The audits for those requirements still appear in the scorecard, marked skipped with the
profile named, and do no work. *Avoid:* exception category

## Web audit

### Locality

The class `anc web` puts a host in before connecting to it: Public, Local, or Metadata. The host's name decides it when
the name is enough, as for `localhost`, an `.internal` name, a single label, or an IP address; otherwise the addresses
the name resolves to decide it, and the most restrictive class among them wins, Metadata over Local over Public. The
class of one resolved or literal address is its address class. The target, each redirect hop, the target's sibling, and
each declared host are all classed.

The target's class bounds the run. A target that is not Public, or whose class could not be established, keeps its
hostname from external DNS resolvers unless the operator opts in, and its run never reads anc.dev's Contract
fingerprint. A redirect hop, sibling, or declared host of another class than the target's is not requested, and a
Metadata host is never contacted. The README's "What `anc web` Sends" section is the user-facing statement of what a run
contacts.

### Audit resolver

The name lookups one `anc web` audit shares. Each name is looked up once per audit, and the Locality check and every
connection read that one answer, so a connection goes to an address the class was decided from. A request that rides the
audit's transport, such as the Contract fingerprint read, classifies through the same resolver, so it classes a host the
way the audit does. A name classed by its shape, such as `localhost`, is first looked up when connecting, and an answer
of another class or a cloud metadata address is refused rather than dialed. A lookup that finds nothing is not kept, so
a later request asks again. A request sent through a proxy is outside it: the proxy resolves the name.

### Contract fingerprint

The identity of the web-audit contract an `anc` build vendors from agentnative-site: twelve hex characters the site
derives from the contract's data and conformance corpus, at the site commit the build pins. anc.dev serves the
fingerprint of the contract it runs at `/api/web-audit/version`, and a run against a public target compares the two to
say when its verdicts may differ from anc.dev's. A different fingerprint means the mirrored data differs, not
necessarily that behavior does, and either side can be the newer one: the pin tracks the site's `dev` branch, and
anc.dev deploys from `main`. anc compares the value it was built with and never computes the hash.
