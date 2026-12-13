#!/usr/bin/env python3
"""Regenerate tests/fixtures/web-audit-divergences.toml.

Replays the vendored conformance corpus through the engine
(tests/web_audit_divergences.rs) and records every element that differs from
its golden. Each element is owned by the newest site commit between
--since and the vendored pin (src/web_audit/vendored/SITE_SHA) that changed
that element of the golden; the owner is the PR number in that commit's
subject. An element no commit in the range changed keeps the owner its current
ledger entry names, else is owned by the newest commit that touched its
scenario.

usage: WEB_AUDIT_SITE_REPO=<agentnative-site checkout> \\
         scripts/web-audit-divergence-ledger.py --since <old site sha>
"""

import argparse
import functools
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LEDGER = ROOT / "tests/fixtures/web-audit-divergences.toml"
HEADER = """\
# Web-audit divergence ledger: every element of the vendored conformance
# corpus the engine does not yet reproduce, one entry per (scenario, element).
# An element is a top-level scorecard field, `row:<check id>`, `unreachable`,
# `document` (bytes differ, fields match), or `requests` (the distinct requests
# differ from the scenario's requests.json). `owner` is the site PR that set
# the golden value the engine misses.
#
# The conformance and handlers suites assert the observed divergences EQUAL
# this ledger: an unledgered divergence fails, and an entry that starts
# matching fails until it is removed, so each port PR drops the entries it
# closes. Entries hold only at the pin they were generated at, which site_sha
# names; an empty ledger names no pin and holds at any. Regenerate after a
# re-pin or a port rather than editing by hand; --since is the pin before the
# re-pin that opened these entries:
#   WEB_AUDIT_SITE_REPO=<site checkout> scripts/web-audit-divergence-ledger.py --since <old pin>
"""


@functools.lru_cache(maxsize=None)
def site_corpus():
    """Where the site keeps the corpus, from the sync script, which owns what is vendored."""
    paths = subprocess.run(
        ["bash", str(ROOT / "scripts/sync-web-audit.sh"), "--site-paths"],
        check=True, capture_output=True, text=True,
    ).stdout.split()
    tests = [path for path in paths if path.endswith("/test")]
    if len(tests) != 1:
        sys.exit(f"error: sync-web-audit.sh --site-paths names no single test tree: {paths}")
    return f"{tests[0]}/conformance/scenarios"


def standing_owners():
    text = LEDGER.read_text() if LEDGER.exists() else ""
    entries = re.findall(r'^scenario = "(.*)"\nelement = "(.*)"\nowner = "(#\d+)"$', text, re.M)
    # A format this misreads would otherwise lose every owner without saying so.
    if len(entries) != text.count("[[divergence]]"):
        sys.exit(f"error: could not read every entry of {LEDGER.relative_to(ROOT)}")
    return {(scenario, element): owner for scenario, element, owner in entries}


def git(repo, *args):
    return subprocess.run(
        ["git", "-C", str(repo), *args], check=True, capture_output=True, text=True
    ).stdout


def recorded_at(repo, rev, scenario, cache, name):
    key = (rev, scenario, name)
    if key not in cache:
        try:
            text = git(repo, "show", f"{rev}:{site_corpus()}/{scenario}/{name}")
            cache[key] = json.loads(text)
        except subprocess.CalledProcessError:
            cache[key] = None
    return cache[key]


def golden_at(repo, rev, scenario, cache):
    return recorded_at(repo, rev, scenario, cache, "scorecard.json")


def element_at(repo, rev, scenario, cache, element):
    if element == "requests":
        return recorded_at(repo, rev, scenario, cache, "requests.json")
    return element_of(golden_at(repo, rev, scenario, cache), element)


def element_of(doc, element):
    if doc is None:
        return ("missing",)
    if element in ("unreachable", "document"):
        return json.dumps(doc, sort_keys=True)
    if element.startswith("row:"):
        rid = element[len("row:"):]
        rows = [r for r in doc.get("results", []) if r.get("id") == rid]
        return json.dumps(rows, sort_keys=True)
    return json.dumps(doc.get(element, ("absent",)), sort_keys=True)


def pr_of(subject):
    found = re.findall(r"\(#(\d+)\)", subject)
    return f"#{found[-1]}" if found else None


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--since", required=True, help="the previous site pin")
    args = parser.parse_args()
    repo = os.environ.get("WEB_AUDIT_SITE_REPO")
    if not repo:
        sys.exit("error: set WEB_AUDIT_SITE_REPO to an agentnative-site checkout")
    pin = (ROOT / "src/web_audit/vendored/SITE_SHA").read_text().strip()

    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "divergences.json"
        env = dict(os.environ, WEB_AUDIT_DIVERGENCE_OUT=str(out))
        subprocess.run(
            ["cargo", "test", "--quiet", "--features", "web", "--test", "web_audit_divergences"],
            cwd=ROOT, env=env, check=True,
        )
        pairs = json.loads(out.read_text())

    # With nothing to attribute, the range may not even resolve: a pin off site dev can
    # name a commit a single-branch clone lacks.
    log = git(repo, "log", "--reverse", "--format=%H %s", f"{args.since}..{pin}", "--", site_corpus()) if pairs else ""
    commits = [line.split(" ", 1) for line in log.splitlines() if line]
    cache = {}
    standing = standing_owners()
    entries = []
    for scenario, element in sorted(map(tuple, pairs)):
        owner = None
        latest_touch = None
        for sha, subject in commits:
            touched = any(
                recorded_at(repo, f"{sha}^", scenario, cache, name) != recorded_at(repo, sha, scenario, cache, name)
                for name in ("scorecard.json", "requests.json")
            )
            if touched:
                latest_touch = subject
            if element_at(repo, f"{sha}^", scenario, cache, element) != element_at(repo, sha, scenario, cache, element):
                owner = (sha, subject)
        # A commit in range that changed this element owns it, and one that names no PR
        # stops here, because any other owner would be a guess. Otherwise a standing entry
        # keeps its owner, so a divergence that outlives a bump never stops the next one,
        # and only a new element falls back to the scenario's newest commit.
        if owner is not None:
            pr = pr_of(owner[1])
            if pr is None:
                sys.exit(f"error: site commit {owner[0][:7]} changed {scenario}/{element} and names no PR")
        else:
            pr = standing.get((scenario, element))
            if pr is None and latest_touch is not None:
                pr = pr_of(latest_touch)
        if pr is None:
            sys.exit(f"error: no site PR owns {scenario}/{element}; widen --since")
        entries.append((scenario, element, pr))

    lines = [HEADER]
    if entries:
        lines.append(f'site_sha = "{pin}"\n')
    for scenario, element, owner in entries:
        lines.append(
            f'\n[[divergence]]\nscenario = "{scenario}"\nelement = "{element}"\nowner = "{owner}"\n'
        )
    LEDGER.write_text("".join(lines))
    print(f"wrote {LEDGER.relative_to(ROOT)}: {len(entries)} entries")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as err:
        said = (err.stderr or "").strip().splitlines()
        sys.exit(f"error: {' '.join(map(str, err.cmd))} exited {err.returncode}" + (f": {said[-1]}" if said else ""))
