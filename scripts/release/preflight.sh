#!/usr/bin/env bash
# Canonical version: 2026.12.21 (generic)
#
# Run release preflight gates against the current checkout.
#
# Usage:
#   scripts/release/preflight.sh <subcommand>
#
# Subcommands:
#   drift         Branch drift: what main carries that dev never received (delegated to drift.sh)
#   canon-drift   Vendored copies against agent-skills' templates (its check-canonical-drift.sh, run from
#                 a tarball of agent-skills main fetched under gh's own login)
#   surface       Establish surface: commits + diff vs last tag, breaking markers
#   smoke         Real-CLI grading over every documented profile (delegated to smoke.sh)
#   surface-smoke Delegated to surface-smoke.sh: the deployed staging URL, else the local server
#   mechanics     Release mechanics sanity (version, lockfile, advisories, toolchain age, leak check,
#                 unguarded docs added to main, diff-B vs the commit a site's verified deploy
#                 stamp names, else origin/dev)
#   changelog-sections
#                 No PR this release carries leaves its changelog entry to its title for want
#                 of a ## Changelog section (generate-changelog.py --audit-sections)
#   semver        Rust only: cargo-semver-checks against the release type the version bump claims
#   all           Run drift, canon-drift, surface, smoke, changelog-sections, semver, mechanics (and
#                 surface-smoke if present)
#
# Post-tag verification (release.yml + homebrew dispatch + finalize-release) lives in
# scripts/release/postflight.sh, that runs AFTER the tag push, not before.
#
# Flags:
#   --smoke-home PATH   Reuse an existing seeded $SMOKE_HOME instead of creating + seeding; it is
#                       never shredded, so shred it yourself when done
#   --no-cleanup        After exit, keep the $SMOKE_HOME a gate seeded (default: shred it); shred a
#                       kept home yourself when done
#   --tag TAG           Override LAST_TAG resolution (default: the newest `v[0-9]*` tag)
#   --staging-url URL   Run surface-smoke against this deployed URL (default: STAGING_URL_DEFAULT
#                       from release.env; with neither, the local server at $LOCAL_URL)
#
# Environment:
#   CHANGELOG_PR_BASE   Branch whose merged PRs changelog-sections reads (default: dev, or main
#                       when origin/dev does not exist)
#   CF_ACCESS_CLIENT_ID, CF_ACCESS_CLIENT_SECRET
#                       Access service token for a gated staging host. Set both for the one command;
#                       the script restarts without them in its environment, so no child can read
#                       them, and hands them to the surface smoke alone, on a pipe
#   CANON_FETCH_TIMEOUT_SECONDS
#                       Whole seconds, 1 to 999999, canon-drift allows each of its two fetches
#                       (default 60). The bound needs a timeout or gtimeout that accepts
#                       --foreground, as GNU's does and BusyBox's does not; with neither, a fetch
#                       runs unbounded
#   SMOKE_HOME          An existing seeded home to reuse, as with --smoke-home; never shredded
#
# Exit codes:
#   0 = all gates passed (or skipped with reason)
#   1 = one or more gates failed
#   2 = setup error (missing dep, unreachable secrets store, etc.)
#
# Dependencies:
#   - the built release binary (project decides how; Rust: cargo build --release)
#   - `gh`, `git`, `jaq`, `tar` on PATH; `yq` if the project's gates need it
#   - `gh` logged in with read access to brettdavies/agent-skills (canon-drift)
#   - 1Password CLI service-account env, if smoke gates seed from `secrets-dev`
#   - ~/.claude/skills/1password/scripts/ for vault reads (via _lib.sh's read_1p)
#
# The shared scaffolding (gate helpers, 1Password reads, shred cleanup, dispatch, surface,
# mechanics) is vendored from ~/.claude/skills/github-repo-setup/ and stays generic, so a
# fix belongs upstream in the template as well. The project-specific smoke gate body lives
# in its own sibling script, smoke.sh.

set -euo pipefail

# Shared output helpers, gate counters, dependency checks, 1Password helper,
# SMOKE_HOME cleanup. Same _lib.sh as postflight.sh and surface-smoke.sh. It comes
# first, by parameter expansion rather than dirname, because sourcing it takes the
# Access service token out of this process's environment, and no child may start
# before that.
RELEASE_DIR=${0%/*}
[[ "$RELEASE_DIR" != "$0" ]] || RELEASE_DIR=.
# shellcheck disable=SC2034  # read by _lib.sh
RELEASE_TAKES_ACCESS_TOKEN=1
# shellcheck disable=SC1091  # sibling _lib.sh, always vendored alongside
. "$RELEASE_DIR/_lib.sh"

# A hand-merged skeleton can outpace a vendored library: delegate_to_subscript in
# an older one reads a flag as the script's path and reports nothing, which passes,
# and one without take_access_token leaves the Access token in the environment.
# --help reads this file alone, so it answers even then.
declare -F take_access_token surface_reachable usage_error require_value >/dev/null || {
  case " $* " in
    *" -h "* | *" --help "*)
      unset CF_ACCESS_CLIENT_ID CF_ACCESS_CLIENT_SECRET
      awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
      exit 0
      ;;
  esac
  echo "scripts/release/_lib.sh is older than this script" >&2
  echo "fix: refresh it from github-repo-setup's copy: cp ~/.claude/skills/github-repo-setup/templates/scripts/release/_lib.sh scripts/release/_lib.sh" >&2
  exit 2
}

REPO_ROOT="$(cd "$RELEASE_DIR/../.." && pwd)"
readonly REPO_ROOT

# Project-specific: path to the built release binary. Adjust per project.
# Rust default: target/release/anc. Override BIN_PATH before invocation if needed.
BIN_PATH="${BIN_PATH:-$REPO_ROOT/target/release/anc}"

# A workspace declares the manifest carrying the tag's version in
# `scripts/release/release.env`, which _lib.sh sources. It goes there rather
# than here because postflight and sync-dev never run through this file.

require_built_binary() {
  [[ -x "$BIN_PATH" ]] || {
    echo "build the release binary first ($BIN_PATH not found)" >&2
    exit 2
  }
}

# EXIT trap. cleanup_canon runs first: under set -e a failing cleanup_smoke
# would end the trap before it. ----------------------------------------------

# 1 once ensure_smoke_home starts a seed, which it does only when no directory
# exists at SMOKE_HOME, so a directory there afterwards is one preflight made. A
# home from --smoke-home or an exported SMOKE_HOME never reaches that point and
# is never shredded. The flag is set before the seed runs because a seed that
# fails after its mktemp exits under set -e before ensure_smoke_home regains
# control, and the half-seeded home can hold credentials. A gate gets its home
# only through ensure_smoke_home: a home made any other way is kept.
SMOKE_SEEDED=0

cleanup_seeded_smoke() {
  [[ "$SMOKE_SEEDED" -eq 1 ]] || return 0
  cleanup_smoke
}

trap 'cleanup_canon; cleanup_seeded_smoke' EXIT

seed_smoke_store() {
  # PROJECT-SPECIFIC. Replace the body with the project's seed recipe.
  # Pattern:
  #   1. SMOKE_HOME=$(mktemp -d -t <project>-preflight-XXXXXX)
  #   2. Read credentials from 1Password (read_1p "<APP-NAME>" <field> || true; it
  #      returns 1 on a missing item or field, and set -e would end the run there)
  #   3. Seed the project's local config (config files, token store, db, etc.)
  #
  # Example skeleton (uncomment + adapt):
  #
  # SMOKE_HOME="$(mktemp -d -t <project>-preflight-XXXXXX)"
  # local app_secret token
  # app_secret=$(read_1p "<APP-NAME>" credential || true)
  # token=$(read_1p "<APP-NAME>" access_token || true)
  # HOME="$SMOKE_HOME" "$BIN_PATH" auth login --token "$token" >/dev/null
  # unset app_secret token

  SMOKE_HOME="$(mktemp -d -t preflight-XXXXXX)"
}

ensure_smoke_home() {
  [[ -n "$SMOKE_HOME" && -d "$SMOKE_HOME" ]] && return 0
  echo "  seeding isolated SMOKE_HOME from 1Password..."
  SMOKE_SEEDED=1
  seed_smoke_store
}

# Gate: surface --------------------------------------------------------------
#
# Generic: confirms what's actually changing since the last release on the
# binary's tag line. Counts feed the human's gut-check on release scope and the
# breaking-marker tally drives the major-version decision.
#
# The window is read on the integration branch (origin/dev, or HEAD in a repo
# without one). Every release squash-merges into main, so its tag shares no
# recent history with dev, and a log from the tag counts dev's whole past. When
# the tag is not an ancestor, the window opens at the commit that synced the tag
# back into dev instead. A PR merged after the previous cut and before that
# commit sits outside this window; generate-changelog.py reads those PRs too, so
# its section, not this count, is the complete list.

# The commit on REF whose subject syncs TAG back, the way generate-changelog.py
# finds it: `chore(release): sync dev after <tag>`, or `backport <tag>` from
# older backport scripts. Only the subject counts, because a later message can
# quote it. Empty when no commit names the tag. awk reads the whole log rather
# than exiting at the match: an early exit leaves git log writing into a closed
# pipe, and under pipefail the SIGPIPE ends the script on any long history.
release_backport_commit() {
  git log --format='%H %s' "$1" 2>/dev/null | awk -v tag="$2" '
    !found {
      subject = substr($0, index($0, " ") + 1)
      split("chore(release): sync dev after |chore(release): backport ", prefixes, "|")
      for (i = 1; i <= 2; i++) {
        lead = prefixes[i] tag
        rest = substr(subject, length(lead) + 1)
        if (index(subject, lead) == 1 && (rest == "" || substr(rest, 1, 1) == " ")) {
          print $1
          found = 1
          break
        }
      }
    }'
}

gate_surface() {
  header "Establish surface"
  local last_tag head_ref window anchor="" commits files breaking
  last_tag="${LAST_TAG:-$(last_release_tag)}"
  [[ -n "$last_tag" ]] || {
    gate_skip "LAST_TAG" "no tags in repo yet (first release); surface is everything on the branch"
    return
  }
  head_ref=origin/dev
  git rev-parse --verify --quiet "$head_ref" >/dev/null 2>&1 || head_ref=HEAD
  window="$last_tag..$head_ref"
  if ! git merge-base --is-ancestor "$last_tag" "$head_ref" 2>/dev/null; then
    anchor=$(release_backport_commit "$head_ref" "$last_tag")
    if [[ -z "$anchor" ]]; then
      gate_skip "LAST_TAG" \
        "$last_tag is no ancestor of $head_ref and no commit there syncs it back; read the surface as origin/main..$head_ref"
      return
    fi
    window="$anchor..$head_ref"
  fi
  # Files compare trees, so they read from the tag directly, minus the guarded
  # set: dev carries engineering docs that never ship.
  local guarded
  guarded=$("$(dirname "$0")/guarded-paths.sh" 2>/dev/null) || guarded='^$'
  # BSD wc pads its count to eight columns, so each count drops its whitespace
  # before it reaches the pass line.
  commits=$(git log "$window" --oneline | wc -l | tr -d '[:space:]')
  files=$(git diff "$last_tag" "$head_ref" --name-only | { grep -Ev "$guarded" || true; } | wc -l | tr -d '[:space:]')
  # Scoped markers count too: `feat(api)!:` is breaking as much as `feat!:`.
  breaking=$(git log "$window" --grep '^[a-z]\+\(([^)]*)\)\?!:' --oneline | wc -l | tr -d '[:space:]')
  gate_pass "LAST_TAG = $last_tag  ($commits commits, $files files, $breaking breaking${anchor:+, counted from its backport ${anchor:0:12} on $head_ref})"
}

# Gate: smoke (delegated to smoke.sh) ---------------------------------------
#
# anc's external dependency is the third-party CLIs it spawns, not a live API,
# so the body lives in scripts/release/smoke.sh: it grades real binaries over
# every documented --audit-profile and holds one fixture that must come back
# failing. Keeping it out of this file leaves the gate roster readable here.

gate_smoke() {
  local smoke_script
  smoke_script="$(dirname "$0")/smoke.sh"
  if [[ ! -x "$smoke_script" ]]; then
    header "Real-world smoke"
    gate_skip "smoke gates" "scripts/release/smoke.sh missing or not executable"
    return
  fi
  header "Real-world smoke (delegated to smoke.sh)"
  delegate_to_subscript "$smoke_script" --bin "$BIN_PATH"
}

# Gate: drift (delegated to drift.sh) ----------------------------------------
#
# Security PRs, hotfixes, and config edits land on main first. The release
# branch is cut from main and then takes dev's changes, so anything main holds
# that dev never received is reverted by the release or collides with it.
# drift.sh lists that set (commits since the last release whose changes dev
# lacks, .github/ parity, and lockfile packages main resolves newer) and
# fails while any exist. Run it before cutting the release branch. Repos
# without a dev branch skip it.

gate_drift() {
  local drift_script
  drift_script="$(dirname "$0")/drift.sh"
  header "Branch drift (delegated to drift.sh)"
  if ! git rev-parse --verify --quiet origin/dev >/dev/null 2>&1; then
    if [[ -e "$drift_script" || -L "$drift_script" ]]; then
      subscript_runnable "$drift_script" || return 0
    fi
    gate_skip "drift" "no origin/dev branch (single-branch repo)"
    return
  fi
  delegate_to_subscript "$drift_script"
}

# Gate: canon-drift ----------------------------------------------------------
#
# `drift` compares main with dev, so a vendored copy both branches hold at the same
# stale version passes it. This gate compares the copies with agent-skills' own
# templates, through that repository's check-canonical-drift.sh and the file map
# it reads. The check runs from a tarball of agent-skills main's current commit,
# fetched under gh's own login because the repository is private, and extracted
# into a temporary directory that the exit trap removes. The script runs with
# PATH, HOME, and TMPDIR only, which keeps every token variable out of its
# environment. It still runs as the caller, with the caller's rights and network:
# HOME stays because its home-relative sources resolve against it, so it can read
# and write what that home holds, gh's stored login included. The gate trusts
# agent-skills main as it trusts a checkout of it.
#
# Every copy must be in sync, absent, a skeleton, or declared repo-owned; any
# other verdict fails the gate, a source the check could not read included,
# since canon's own exit code counts only the drift verdicts. A canon the gate
# could not fetch, or a check that could not run, fails too: a release cannot be
# checked against canon it never saw.

readonly CANON_REPO="brettdavies/agent-skills"
readonly CANON_CHECK="github-repo-setup/scripts/check-canonical-drift.sh"
# Each fetch takes under 2 s on a fast link. The tarball is about 7 MB, so 60 s
# still covers a link near 1 Mbit/s.
CANON_FETCH_TIMEOUT_SECONDS="${CANON_FETCH_TIMEOUT_SECONDS:-60}"
CANON_TMP=""

cleanup_canon() {
  [[ -n "$CANON_TMP" && -d "$CANON_TMP" ]] || return 0
  # Under set -e a failing rm would end the exit trap before cleanup_smoke.
  rm -rf -- "$CANON_TMP" || true
  CANON_TMP=""
}

# canon_failure DETAIL [FIX]: the gate's one failure, then the tree is gone.
canon_failure() {
  gate_fail "canon-drift" "$1" "${2:-}"
  cleanup_canon
}

# canon_fetch ARGS...: `gh api ARGS`, bounded when this machine has a timeout or
# gtimeout that accepts --foreground, with its stderr in $CANON_TMP/err. Returns
# 124 only when the bound ended it, naming that in the same file, and 1 for any
# other failure.
# --foreground keeps gh in the script's process group, so Ctrl-C still reaches it.
canon_fetch() {
  local bound=() tool rc=0 started=$SECONDS
  # The probe passes over a missing tool and BusyBox's, which has no --foreground.
  for tool in timeout gtimeout; do
    "$tool" --foreground 1 true >/dev/null 2>&1 || continue
    bound=("$tool" --foreground -k 5 "$CANON_FETCH_TIMEOUT_SECONDS")
    break
  done
  # Under set -u, bash before 4.4 rejects a bare expansion of an empty array.
  ${bound[@]+"${bound[@]}"} gh api "$@" 2>"$CANON_TMP/err" || rc=$?
  [[ "$rc" -ne 0 ]] || return 0
  # timeout exits 137 for its own -k kill and for any other SIGKILL; only its
  # own comes after the bound.
  if [[ ${#bound[@]} -gt 0 && ($rc -eq 124 || $rc -eq 137) ]] \
    && ((SECONDS - started >= CANON_FETCH_TIMEOUT_SECONDS)); then
    echo "the fetch did not finish in ${CANON_FETCH_TIMEOUT_SECONDS}s" >"$CANON_TMP/err"
    return 124
  fi
  return 1
}

gate_canon_drift() {
  header "Canon drift (vendored copies against $CANON_REPO)"
  require_bin gh
  require_bin jaq
  require_bin tar

  local rerun="scripts/release/preflight.sh canon-drift"
  local auth_fix="check gh auth status: the gate reads $CANON_REPO, a private repository, with gh's own login; then rerun $rerun"
  local sha tree status=0 records summary in_sync owned drifted fetched=0 fix timeout_fix

  # The elapsed-time test is integer arithmetic, which wraps in 64 bits, and
  # timeout reads 0 as no bound.
  if [[ ! "$CANON_FETCH_TIMEOUT_SECONDS" =~ ^[1-9][0-9]{0,5}$ ]]; then
    canon_failure "CANON_FETCH_TIMEOUT_SECONDS is '$CANON_FETCH_TIMEOUT_SECONDS', not a whole number of seconds from 1 to 999999" \
      "unset it for the 60s default, or rerun as CANON_FETCH_TIMEOUT_SECONDS=120 $rerun"
    return
  fi
  # The suggested bound stays inside the range the check above accepts.
  timeout_fix="check that this machine reaches api.github.com; if the fetch is only slow, rerun as CANON_FETCH_TIMEOUT_SECONDS=$((CANON_FETCH_TIMEOUT_SECONDS * 3 > 999999 ? 999999 : CANON_FETCH_TIMEOUT_SECONDS * 3)) $rerun"
  CANON_TMP=$(mktemp -d "${TMPDIR:-/tmp}/preflight-canon-XXXXXX")
  tree="$CANON_TMP/tree"
  mkdir "$tree"

  # heads/main names the branch; a bare main can resolve to a tag of that name.
  sha=$(canon_fetch "repos/$CANON_REPO/commits/heads/main" --jq .sha) || fetched=$?
  if [[ "$fetched" -ne 0 || ! "$sha" =~ ^[0-9a-f]{40}$ ]]; then
    fix=$auth_fix
    [[ "$fetched" -ne 124 ]] || fix=$timeout_fix
    canon_failure "could not read the current commit of $CANON_REPO main: $(tr '\n' ' ' <"$CANON_TMP/err" | head -c 300)" "$fix"
    return
  fi
  printf "  canon: %s main at %s\n" "$CANON_REPO" "$sha"

  # A file, not a pipe into tar: under pipefail tar's status on a cut-off stream
  # would replace the one that says the bound ended the fetch.
  canon_fetch "repos/$CANON_REPO/tarball/$sha" >"$CANON_TMP/canon.tar.gz" || fetched=$?
  if [[ "$fetched" -ne 0 ]] || ! tar -xzf "$CANON_TMP/canon.tar.gz" -C "$tree" --strip-components=1 2>>"$CANON_TMP/err"; then
    fix=$auth_fix
    [[ "$fetched" -ne 124 ]] || fix=$timeout_fix
    canon_failure "could not fetch and extract the tarball of $CANON_REPO at $sha: $(tr '\n' ' ' <"$CANON_TMP/err" | head -c 300)" "$fix"
    return
  fi
  if [[ ! -f "$tree/$CANON_CHECK" ]]; then
    canon_failure "$CANON_REPO at $sha has no $CANON_CHECK" \
      "read github-repo-setup/references/canonical-source-pointers.md in that tree for where the check moved, set CANON_CHECK in scripts/release/preflight.sh to it, then rerun $rerun"
    return
  fi

  records=$(env -i HOME="$HOME" PATH="$PATH" TMPDIR="${TMPDIR:-/tmp}" bash "$tree/$CANON_CHECK" --json "$REPO_ROOT" 2>"$CANON_TMP/err") || status=$?
  if [[ "$status" -gt 1 ]]; then
    canon_failure "the check exited $status before it compared the copies: $(tr '\n' ' ' <"$CANON_TMP/err" | head -c 300)" \
      "run $CANON_CHECK from a checkout of $CANON_REPO at $sha against this repository to see why, then rerun $rerun"
    return
  fi

  # A message is cut where it repeats the stamps, which the line above it already
  # names, and where it names the cp command that refreshes a copy, which points
  # into the tree this gate removes.
  # shellcheck disable=SC2016  # jaq program, not a shell expansion
  if ! summary=$(printf '%s\n' "$records" | jaq -rs '
    def stamp(d; v): if d == null then "none" else d + (if v == null then "" else " (" + v + ")" end) end;
    def failing: .reason != "in-sync" and .reason != "absent" and .reason != "skeleton" and .reason != "repo-owned";
    "\([.[] | select(.reason == "in-sync")] | length)",
    "\([.[] | select(.reason == "repo-owned") | .dest] | join(", "))",
    ([.[] | select(failing)
      | "\(.dest): \(.reason), copy stamp \(stamp(.copy_stamp; .copy_variant)), canon stamp \(stamp(.source_stamp; .source_variant))\n      \(.message | split(" (copy stamp ")[0] | split("; refresh: cp ")[0])"]
      | join("\n    "))' 2>"$CANON_TMP/err"); then
    canon_failure "the check's output is not JSON records: $(tr '\n' ' ' <"$CANON_TMP/err" | head -c 300)" \
      "run $CANON_CHECK from a checkout of $CANON_REPO at $sha against this repository to see what it prints, then rerun $rerun"
    return
  fi
  {
    IFS= read -r in_sync
    IFS= read -r owned
    IFS= read -r -d '' drifted
  } <<<"$summary" || true
  drifted=${drifted%$'\n'}
  if [[ -n "$drifted" ]]; then
    fix="refresh each file from its source in $CANON_REPO at ${sha:0:12} (github-repo-setup/references/canonical-source-pointers.md there says how), or keep a difference: canonical:repo-begin and canonical:repo-end around the lines that differ in a normalized or section entry, or canonical: repo-owned in the first 10 lines of a file in a verbatim entry, which stops the check from comparing that file; then rerun $rerun"
    # An unread source is this machine's gap, and repo-owned would end that file's
    # comparison for good.
    [[ "$drifted" != *": source-missing, "* ]] \
      || fix="for each source-missing file, put the source its message names on this machine (a ~/ source comes from the maintainer's dotfiles) and do not declare the copy repo-owned; for a drifted file, $fix"
    canon_failure "$drifted" "$fix"
    return
  fi
  if [[ "$status" -ne 0 ]]; then
    canon_failure "the check exited $status and named no drifted copy" \
      "run $CANON_CHECK from a checkout of $CANON_REPO at $sha against this repository, then rerun $rerun"
    return
  fi
  if [[ "${in_sync:-0}" -eq 0 ]]; then
    canon_failure "the check reported no copy in sync, so it compared nothing" \
      "run $CANON_CHECK from a checkout of $CANON_REPO at $sha against this repository, then rerun $rerun"
    return
  fi
  gate_pass "$in_sync copies match $CANON_REPO at ${sha:0:12}${owned:+; declared repo-owned, so not compared: $owned}"
  cleanup_canon
}

# Gate: surface-smoke (optional delegation) ----------------------------------
#
# If the project ships an HTTP / MCP / gRPC surface that needs a callable
# smoke suite (transport + tools + auth), put it in scripts/release/surface-
# smoke.sh and the `all` runner picks it up automatically. The sub-script
# must accept --result-file PATH per the contract in _lib.sh's
# delegate_to_subscript helper. Pre-flight runs it against a deployed staging
# URL when one is set (--staging-url, else STAGING_URL_DEFAULT) and against a
# local dev instance otherwise; post-flight runs the SAME script against the
# deployed env.

gate_surface_smoke() {
  local surface_script url="${STAGING_URL:-${STAGING_URL_DEFAULT:-}}"
  surface_script="$(dirname "$0")/surface-smoke.sh"
  if ! repo_declares_surface && skip_unvendored "$surface_script"; then
    return
  fi
  if ! repo_declares_surface && [[ ! -e "$surface_script" && ! -L "$surface_script" ]]; then
    header "Surface smoke"
    gate_fail "surface-smoke" "the repo declares no deployed URL and ships no surface-smoke.sh, so this gate never ran" "vendor surface-smoke.sh and set STAGING_URL_DEFAULT in scripts/release/release.env, or run all, which skips it: $0 all"
    return
  fi
  header "Surface smoke (delegated to surface-smoke.sh)"
  subscript_runnable "$surface_script" || return 0
  # Project picks the local URL the surface runs against; common defaults:
  #   bunx wrangler dev   → http://localhost:8787
  #   uvicorn / fastapi   → http://localhost:8000
  #   cargo run --release → http://localhost:3000
  # A deployed staging URL (--staging-url, else STAGING_URL_DEFAULT from
  # release.env, the same default postflight reads) is smoked as given: an
  # unreachable deployment is a failure, not a skip. Without one, the local
  # server is the target, and surface_reachable decides when it is not running.
  if [[ -z "$url" ]]; then
    url="${LOCAL_URL:-http://localhost:8787}"
    surface_reachable "$url" || return 0
    # The token is for a deployed staging host, so the local server gets none.
    delegate_to_subscript "$surface_script" "$url"
    return
  fi
  delegate_to_subscript --with-access-token "$surface_script" "$url"
}

# Gate: semver ----------------------------------------------------------------
#
# Rust only. cargo-semver-checks compares the crate's public API against the
# last published version and fails when the change is bigger than the version
# claims. The release type comes from the version bump itself (_lib.sh's
# semver_release_type), not from commit markers: a break reaches the branch
# whether or not its commit carried a `!`, so the manifest version is the only
# honest statement of what this release claims to be.
#
# Each package is read against its own tag line. The release package's bump is
# over the newest `v` tag, and in a workspace its check names it, so a library
# is never held to the binary's bump. Each member whose release is pending (no
# tag yet at its version) gets its own check, its bump read over the newest tag
# carrying its declared tag_prefix.
gate_semver() {
  header "Semver (public API vs the claim)"
  [[ -f Cargo.toml ]] || {
    gate_skip "semver" "no Cargo.toml (non-Rust repo)"
    return
  }
  have_bin cargo || {
    gate_skip "semver" "cargo not installed"
    return
  }
  if ! cargo semver-checks --version >/dev/null 2>&1; then
    gate_skip "semver" "cargo-semver-checks not installed (cargo install cargo-semver-checks)"
    return
  fi

  local last_tag release_type package=""
  last_tag="${LAST_TAG:-$(last_release_tag)}"
  if [[ -z "$last_tag" ]]; then
    gate_skip "semver" "no previous tag to compare against (first release)"
  else
    [[ "$(release_manifest)" == "Cargo.toml" ]] || package=$(project_crate 2>/dev/null || true)
    release_type=$(semver_release_type "$last_tag")
    semver_check "semver" "$package" "$last_tag" "$release_type"
  fi

  local name prefix version member_tag
  while IFS=$'\t' read -r name _ prefix _ version; do
    [[ -n "$name" && -n "$version" ]] || continue
    git rev-parse --verify --quiet "refs/tags/$prefix$version" >/dev/null && continue
    member_tag=$(last_tag_on_line "$prefix")
    if [[ -z "$member_tag" ]]; then
      gate_skip "semver ($name)" "no $prefix tag to compare against (first $name release)"
      continue
    fi
    release_type=$(semver_release_type "${member_tag#"$prefix"}" "$version")
    semver_check "semver ($name)" "$name" "$member_tag" "$release_type"
  done < <(release_members)
}

# One cargo-semver-checks run for gate_semver: the package to check (empty for a
# single-package repo), the tag whose version the release type was read
# against, and that release type. The tag is the baseline too: without
# --baseline-rev the tool compares with the crate's newest registry release,
# which a crate never published lacks and a published one can trail or lead.
semver_check() {
  local label=$1 package=$2 baseline=$3 release_type=$4
  local args=(check-release --baseline-rev "$baseline" --release-type "$release_type")
  [[ -z "$package" ]] || args+=(--package "$package")
  local out rc
  out=$(cargo semver-checks "${args[@]}" 2>&1) && rc=0 || rc=$?
  if [[ $rc -eq 0 ]]; then
    gate_pass "${package:+$package: }public API change fits a $release_type release (baseline $baseline)"
  elif grep -q '^--- failure' <<<"$out"; then
    gate_fail "$label" \
      "the API change does not fit the $release_type bump this version claims over $baseline; re-run \`cargo semver-checks ${args[*]}\` for the detail"
  else
    # cargo-semver-checks reports a break as `--- failure` blocks. A non-zero
    # exit without one means it compared nothing, typically a rustdoc build that
    # failed, so the API question is still open rather than answered "no".
    gate_skip "$label" \
      "cargo-semver-checks did not compare the API with $baseline (exit $rc): $(grep -m1 '^error:' <<<"$out" || tail -n 1 <<<"$out")"
  fi
}

# Gate: changelog-sections ---------------------------------------------------
#
# generate-changelog.py owns the rules for reading a PR body, so it runs the
# audit: `--audit-sections` names the PRs whose entry would fall back to their
# title because the body never offered the changelog section. It reads the PRs
# from the integration branch's history since the previous release on the tag
# line, as the changelog itself does, so stacked PRs are among them and a
# member's tag never moves the binary's window. A section left empty on purpose
# passes, because the generator reads it as "nothing for this crate".
#
# One audit per changelog the release writes: the release package's, and each
# workspace member whose release is pending (no tag yet at its version), each
# under the heading its [package.metadata.changelog] table declares.
gate_changelog_sections() {
  header "PR changelog sections"
  if [[ ! -x "$REPO_ROOT/scripts/generate-changelog.py" ]]; then
    gate_skip "PR changelog sections" "scripts/generate-changelog.py not vendored"
    return
  fi
  have_bin gh || {
    gate_skip "PR changelog sections" "gh not installed"
    return
  }

  local base
  base="${CHANGELOG_PR_BASE:-dev}"
  git -C "$REPO_ROOT" rev-parse --verify --quiet "origin/$base" >/dev/null 2>&1 || base="main"

  local targets=() name prefix version
  targets+=("$(cd "$REPO_ROOT" && changelog_crate_args)")
  while IFS=$'\t' read -r name _ prefix _ version; do
    [[ -n "$name" && -n "$version" ]] || continue
    git -C "$REPO_ROOT" rev-parse --verify --quiet "refs/tags/$prefix$version" >/dev/null && continue
    targets+=("--crate $name --tag $prefix$version")
  done < <(cd "$REPO_ROOT" && release_members)

  local target label out
  for target in "${targets[@]}"; do
    label="PR changelog sections"
    if [[ "$target" == --crate* ]]; then
      read -r _ name _ <<<"$target"
      label="$label ($name)"
    fi
    # shellcheck disable=SC2086  # target is a flag list, split on purpose
    if out=$(cd "$REPO_ROOT" && scripts/generate-changelog.py --audit-sections --dev-branch "$base" $target 2>&1); then
      gate_pass "$label: ${out%%$'\n'*}"
    else
      gate_fail "$label" "$out"
    fi
  done
}

# Gate: mechanics ------------------------------------------------------------
#
# Mostly generic; the Rust-specific lines (Cargo.toml, rust-toolchain.toml,
# cargo deny) are annotated. Adapt for non-Rust projects: VERSION file or
# package.json/pyproject.toml/go.mod for the version source; project's own
# dep-advisory scanner; project's own pinned toolchain marker.

# migration_guide_check CHANGELOG VERSION: a 1.0+ release that keeps its major
# and carries `### Breaking changes` ships docs/migrating/v<VERSION>.md, which
# says what broke and how to move to the new behavior. The guide has text and is
# tracked by git, so the release commit carries it. A 0.x release, a major, and
# a first release need no guide.
migration_guide_check() {
  local changelog=$1 version=$2 major previous guide problem=
  [[ "$version" =~ ^([0-9]+)\.[0-9]+\.[0-9]+$ ]] || return 0
  major=${BASH_REMATCH[1]}
  [[ "$major" -ge 1 ]] || return 0
  # The match runs inside awk: a `grep -q` after a pipe would stop reading at the
  # first match, and under pipefail the writer's SIGPIPE on a large section
  # would read as no breaking changes.
  awk '/^## \[/ { if (seen) exit; seen = 1 } seen && /^### Breaking changes/ { found = 1; exit } END { exit !found }' \
    "$changelog" || return 0
  previous=$(git tag --list 'v[0-9]*' --sort=-version:refname | grep -vxF "v$version" | head -n 1 || true)
  [[ "$previous" =~ ^v([0-9]+)\. && "${BASH_REMATCH[1]}" -eq "$major" ]] || return 0
  guide="docs/migrating/v$version.md"
  if [[ ! -f "$guide" ]]; then
    problem="does not exist"
  elif [[ ! -s "$guide" ]]; then
    problem="is empty"
  elif ! git ls-files --error-unmatch -- "$guide" >/dev/null 2>&1; then
    problem="is not tracked by git"
  fi
  if [[ -z "$problem" ]]; then
    gate_pass "$guide exists ($version keeps major $major over $previous with ### Breaking changes)"
  else
    gate_fail "migration guide" "$version keeps major $major over $previous, its changelog carries ### Breaking changes, and $guide $problem
    fix: write and commit $guide: what broke and how to move to the new behavior (references/versioning.md in github-repo-setup shows what a guide holds)"
  fi
}

gate_mechanics() {
  header "Release mechanics sanity"
  local project_version changelog_version site="" stamp_sha=""

  # The version a release tag names: the release manifest's for Rust, which a
  # virtual workspace names in release.env. A site's is the deploy stamp its
  # changelog heading carries, checked below with site-version.sh. Non-Rust:
  # swap for the project's source of truth.
  if [[ -n "${SITE_VERSION_BASE:-}" ]]; then
    site=1
    project_version=""
    gate_pass "site version: the deploy stamp at base $SITE_VERSION_BASE (scripts/release/site-version.sh)"
  elif [[ -f Cargo.toml ]]; then
    project_version=$(project_version)
    gate_pass "$(release_manifest) version = $project_version"
    if [[ -f Cargo.lock ]]; then
      gate_pass "Cargo.lock present"
    else
      gate_fail "Cargo.lock" "missing"
    fi
  elif [[ -f package.json ]]; then
    project_version=$(jaq -r .version package.json)
    gate_pass "package.json version = $project_version"
  elif [[ -f pyproject.toml ]]; then
    project_version=$(grep -m1 '^version = ' pyproject.toml | sed -E 's/^version = "(.*)"/\1/' || true)
    gate_pass "pyproject.toml version = $project_version"
  elif [[ -f VERSION ]]; then
    project_version=$(<VERSION)
    gate_pass "VERSION = $project_version"
  else
    gate_skip "project version" "no Cargo.toml / package.json / pyproject.toml / VERSION found"
    project_version=""
  fi

  if [[ -n "$site" ]]; then
    :
  elif [[ -x "$BIN_PATH" && -n "$project_version" ]]; then
    local bin_version
    bin_version=$("$BIN_PATH" --version 2>/dev/null | awk '{print $NF}')
    if [[ "$bin_version" == "$project_version" ]]; then
      gate_pass "$BIN_PATH --version = $bin_version (matches project version)"
    else
      gate_fail "$BIN_PATH --version mismatch" "binary=$bin_version project=$project_version"
    fi
  else
    gate_skip "binary --version" "build the release binary first ($BIN_PATH)"
  fi

  # The changelog the release notes are cut from. One that release.env names
  # must exist; a repo that declares none and keeps no CHANGELOG.md has
  # nothing to check.
  local release_changelog
  release_changelog=$(release_changelog)
  if [[ -f "$release_changelog" ]]; then
    changelog_version=$(grep -m1 -oE '^## \[[0-9]+\.[0-9]+\.[0-9]+(-g[0-9a-f]{7})?\]' "$release_changelog" | tr -d '[]## ' || true)
    if [[ -n "$site" ]]; then
      local verified
      if [[ ! -x scripts/release/site-version.sh ]]; then
        gate_fail "$release_changelog top section" "scripts/release/site-version.sh is not vendored
    fix: copy templates/scripts/release/site-version.sh from github-repo-setup to scripts/release/"
      elif git rev-parse --verify --quiet "refs/tags/v$changelog_version" >/dev/null; then
        gate_fail "$release_changelog top section = [$changelog_version]" "v$changelog_version is already tagged, so this is a released section, not this release's
    fix: re-cut the release with scripts/release/cut-release-branch.sh, which writes the section for the next stamp"
      elif verified=$(scripts/release/site-version.sh --verify "v$changelog_version" 2>&1); then
        gate_pass "$release_changelog top section = [$changelog_version] (site-version.sh: ${verified#v"$changelog_version" })"
        stamp_sha=${verified#* is the stamp of }
        stamp_sha=${stamp_sha%% *}
        [[ $stamp_sha =~ ^[0-9a-f]{40,64}$ ]] || stamp_sha=""
      else
        gate_fail "$release_changelog top section = [${changelog_version:-none}]" "$verified"
      fi
    elif [[ -n "$project_version" ]]; then
      if [[ "$changelog_version" == "$project_version" ]]; then
        gate_pass "$release_changelog top section = [$changelog_version] (matches project version)"
      else
        gate_fail "$release_changelog mismatch" "changelog=$changelog_version project=$project_version"
      fi
    fi
    migration_guide_check "$release_changelog" "$project_version"
    # The heading, not the text: a released section may quote `[Unreleased]`.
    if grep -qE '^## \[Unreleased\]' "$release_changelog"; then
      gate_fail "$release_changelog" "has [Unreleased] placeholder"
    else
      gate_pass "$release_changelog has no [Unreleased] placeholder"
    fi
  elif [[ -n "${RELEASE_CHANGELOG:-}" ]]; then
    gate_fail "$release_changelog" "missing; release.env names it as the release changelog"
  fi

  # Each workspace member on its own tag line, checked while its release is
  # pending: no `<tag_prefix><version>` tag exists yet, so the library
  # pipeline will cut its notes from that section. The cut script writes only
  # the release package's changelog, so this is what catches a member's that
  # the operator forgot.
  local name prefix member_changelog member_version member_top
  while IFS=$'\t' read -r name _ prefix member_changelog member_version; do
    [[ -n "$name" && -n "$member_version" ]] || continue
    if git rev-parse --verify --quiet "refs/tags/$prefix$member_version" >/dev/null; then
      gate_pass "$member_changelog not checked ($name $member_version is released as $prefix$member_version)"
      continue
    fi
    if [[ ! -f "$member_changelog" ]]; then
      gate_fail "$member_changelog" "missing; a $name release is pending (scripts/generate-changelog.py --crate $name --from-dev-prs --tag $prefix$member_version)"
      continue
    fi
    member_top=$(grep -m1 -oE '^## \[[0-9]+\.[0-9]+\.[0-9]+\]' "$member_changelog" | tr -d '[]## ' || true)
    if [[ "$member_top" == "$member_version" ]]; then
      gate_pass "$member_changelog top section = [$member_top] (matches $name $member_version)"
    else
      gate_fail "$member_changelog" "top section=${member_top:-none} $name=$member_version; a $name release is pending (regenerate with scripts/generate-changelog.py --crate $name --from-dev-prs --tag $prefix$member_version)"
    fi
    if grep -qE '^## \[Unreleased\]' "$member_changelog"; then
      gate_fail "$member_changelog" "has [Unreleased] placeholder"
    fi
  done < <(release_members)

  # Rust: toolchain quarantine. Skip for non-Rust.
  if [[ -f rust-toolchain.toml ]]; then
    local toolchain_channel release_date_match
    toolchain_channel=$(grep -m1 'channel = ' rust-toolchain.toml | sed -E 's/.*"([^"]+)".*/\1/' || true)
    release_date_match=$(grep -m1 'released' rust-toolchain.toml | grep -oE '[0-9]{4}-[0-9]{2}-[0-9]{2}' || true)
    if [[ -n "$release_date_match" ]]; then
      local age_days
      age_days=$((($(date +%s) - $(epoch_of_date "$release_date_match")) / 86400))
      if [[ $age_days -ge 3 ]]; then
        gate_pass "rust-toolchain channel=$toolchain_channel (released $release_date_match, $age_days days ago; 3-day quarantine satisfied)"
      else
        gate_fail "rust-toolchain quarantine" "channel $toolchain_channel released $release_date_match ($age_days days ago) is inside 3-day window"
      fi
    else
      gate_skip "rust-toolchain quarantine" "no 'released YYYY-MM-DD' comment found in rust-toolchain.toml"
    fi
  fi

  # Rust: cargo deny check advisories. Swap for the project's scanner.
  if command -v cargo >/dev/null 2>&1 && [[ -f deny.toml ]]; then
    if cargo deny check advisories >/dev/null 2>&1; then
      gate_pass "cargo deny check advisories"
    else
      gate_fail "cargo deny check advisories" "see cargo deny check advisories"
    fi
  fi

  # Generic: the three screens below match against the guarded set the
  # workflow enforces, resolved by guarded-paths.sh, so this copy cannot drift
  # from what guard-main-docs rejects. A copy that omits a guarded path
  # reports a real leak as clean.
  local guarded ship_base
  if ! guarded=$("$(dirname "$0")/guarded-paths.sh" 2>/dev/null); then
    gate_fail "guarded-path list" "scripts/release/guarded-paths.sh resolved no pattern" "run scripts/release/guarded-paths.sh and fix what it reports, then rerun mechanics"
    return
  fi
  ship_base="${LAST_TAG:-origin/main}"
  git rev-parse --verify --quiet origin/main >/dev/null 2>&1 && ship_base=origin/main

  # Leak check: no guarded path added or modified in what the release ships to
  # main. --diff-filter=ACMR, as in cut-release-branch.sh's check B: a release
  # that removes a guarded doc main still carries from before the guard existed
  # lists the removal too, and that is cleanup, not a leak.
  local leaked
  leaked=$(git diff -z --diff-filter=ACMR "$ship_base..HEAD" --name-only 2>/dev/null | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -E "$guarded" || true)
  if [[ -z "$leaked" ]]; then
    gate_pass "leak check (guarded paths): clean"
  else
    gate_fail "leak check" "guarded paths in diff vs $ship_base: $(echo "$leaked" | tr '\n' ' ')" "take them off the release branch: restore each to its copy on $ship_base, or remove the ones it lacks, then commit and rerun mechanics"
  fi

  # The leak check screens against the registered set, so it is blind to a
  # category nobody registered yet. Enumerate what the release adds to main
  # (anything under docs/, plus markdown anywhere, so a root-level glossary
  # shows up) and put every unguarded doc in front of a human. --no-renames,
  # because rename detection reports a doc moved from one main carries as R,
  # and the A filter then drops it.
  local added_docs
  added_docs=$(git diff -z --no-renames "$ship_base..HEAD" --diff-filter=A --name-only 2>/dev/null | LC_ALL=C tr '\n\0' '\001\n' \
    | LC_ALL=C grep -E '(^docs/|\.md$)' | LC_ALL=C grep -Ev "$guarded" || true)
  if [[ -z "$added_docs" ]]; then
    gate_pass "no unguarded docs newly added to main"
  else
    gate_skip "unguarded docs added to main (confirm each is meant to ship)" "$(echo "$added_docs" | tr '\n' ' ')"
  fi

  # diff-B: this branch against what dev holds. A site's verified stamp names
  # the dev commit the release was cut from, and origin/dev can move past it
  # after the cut, so that commit is the target when there is one. Excluding
  # all of docs/ would hide a missed pick under a directory that ships to main,
  # so exclude only the guarded set. Version files and the regenerated
  # changelogs are release-only by design, at any depth, so a workspace
  # member's bump and changelog read as release edits; cut-release-branch.sh's
  # check A excludes the same set.
  if git rev-parse --verify --quiet origin/dev >/dev/null 2>&1; then
    local missed against="${stamp_sha:-origin/dev}" label="origin/dev"
    [[ -z "$stamp_sha" ]] || label="${stamp_sha:0:12}, the commit the stamp names"
    missed=$(git diff -z "HEAD..$against" --name-only 2>/dev/null | LC_ALL=C tr '\n\0' '\001\n' | LC_ALL=C grep -Ev "$guarded" \
      | LC_ALL=C grep -Ev '^((.*/)?(Cargo\.toml|Cargo\.lock|package\.json|package-lock\.json|bun\.lock|pyproject\.toml|uv\.lock|VERSION|CHANGELOG\.md))$' || true)
    if [[ -z "$missed" ]]; then
      gate_pass "diff-B: no missed picks vs $label"
    else
      gate_skip "diff-B" "this branch differs from $label (review each): $(echo "$missed" | head -5 | tr '\n' ' ')"
    fi
  else
    gate_skip "diff-B" "no origin/dev branch"
  fi
}

# Main dispatcher ------------------------------------------------------------

# usage [CODE]: prints the header and exits CODE, 2 (a usage error) by default;
# --help passes 0.
usage() {
  print_usage_header
  exit "${1:-2}"
}

LAST_TAG=""
STAGING_URL=""
SUBCMD=""

while [[ $# -gt 0 ]]; do
  # NO_CLEANUP is read by _lib.sh's EXIT-trap cleanup, not within this file.
  # shellcheck disable=SC2034
  case "$1" in
    --smoke-home)
      require_value "$1" $# "${2-}"
      SMOKE_HOME="$2"
      shift 2
      ;;
    --no-cleanup)
      NO_CLEANUP=1
      shift
      ;;
    --tag)
      require_value "$1" $# "${2-}"
      LAST_TAG="$2"
      shift 2
      ;;
    --staging-url)
      require_value "$1" $# "${2-}"
      STAGING_URL="$2"
      shift 2
      ;;
    -h | --help) usage 0 ;;
    drift | canon-drift | surface | smoke | mechanics | changelog-sections | semver | surface-smoke | all)
      SUBCMD="$1"
      shift
      ;;
    post-tag)
      echo "post-tag moved to scripts/release/postflight.sh, run that after the tag push" >&2
      exit 2
      ;;
    *) usage_error "unknown arg: $1" "see this script's --help for the flags and subcommands it takes" ;;
  esac
done

[[ -n "$SUBCMD" ]] || {
  echo "no subcommand given" >&2
  echo "fix: name a subcommand, for example 'all'; this script's --help lists them" >&2
  usage
}

case "$SUBCMD" in
  drift) gate_drift ;;
  canon-drift) gate_canon_drift ;;
  surface) gate_surface ;;
  smoke) gate_smoke ;;
  mechanics) gate_mechanics ;;
  changelog-sections) gate_changelog_sections ;;
  semver) gate_semver ;;
  surface-smoke) gate_surface_smoke ;;
  all)
    gate_drift
    gate_canon_drift
    gate_surface
    gate_smoke
    gate_surface_smoke
    gate_changelog_sections
    gate_semver
    gate_mechanics
    ;;
esac

print_summary

[[ $FAIL_COUNT -eq 0 ]] || exit 1
