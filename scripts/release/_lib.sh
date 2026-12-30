#!/usr/bin/env bash
# Canonical version: 2026.12.21 (generic)
#
# Shared bash utilities for the release-(pre|post)flight orchestrators and any
# project-authored surface-smoke suite that wants to participate in the
# orchestrator's PASS/FAIL/SKIP accounting. Source via:
#
#   . "$(dirname "$0")/_lib.sh"
#
# A script that may start with the Access service token exported opts in instead,
# with these two lines in this order and nothing above the second that may start a
# child (see line_before_lib below), since a child such as dirname would start
# before the token is taken off the environment (see take_access_token below):
#
#   RELEASE_TAKES_ACCESS_TOKEN=1
#   . "${0%/*}/_lib.sh"
#
# Provides:
#   - Color helpers (C_RED, C_GRN, C_YLW, C_RST, C_BLD), empty when stdout is
#     not a TTY, so output is clean in CI logs.
#   - Gate counters (PASS_COUNT, FAIL_COUNT, SKIP_COUNT) and emitters
#     (gate_pass, gate_fail, gate_skip).
#   - Section header helper, and a path-list renderer for gate detail
#     (count_and_list).
#   - Dependency checks (require_bin, have_bin).
#   - 1Password helper (read_1p) routing through the brettdavies 1password skill.
#   - Final summary printer (print_summary).
#   - Argument-loop refusals (usage_error, require_value).
#   - Access service token handoff (take_access_token): the token never sits in
#     a process's environment, and RELEASE_ACCESS_TOKEN_FD is its non-secret marker.
#   - Sub-script delegation (delegate_to_subscript) for surface-smoke aggregation,
#     failing a gate that never ran (skip_unvendored spares an optional one), and
#     the surface-smoke gate's reachability probe (surface_reachable).
#
# Idempotent: safe to source multiple times. Re-sourcing is a no-op so the
# `readonly` declarations on color constants don't fail.

if [[ -n "${_RELEASE_LIB_SOURCED:-}" ]]; then
  return 0
fi
_RELEASE_LIB_SOURCED=1
# Under allexport the assignment exports it, and a script this one starts would
# then skip loading the library it sources.
export -n _RELEASE_LIB_SOURCED

# Require bash >= 4.4: associative arrays, mapfile, and safe empty-array
# expansion under `set -u`. Sourced, so return (not exit) to avoid killing an
# interactive shell; the sourcing script aborts on the non-zero return.
if ((BASH_VERSINFO[0] < 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] < 4))); then
  printf 'error: bash >= 4.4 required, but this is bash %s.\n' "${BASH_VERSION:-unknown}" >&2
  printf 'Install a newer bash: brew install bash\n' >&2
  # shellcheck disable=SC2317  # `exit` runs only when executed rather than sourced
  return 1 2>/dev/null || exit 1
fi

# Access service token -------------------------------------------------------
#
# The token is for the surface smoke alone. A process that starts with it in its
# environment holds it in /proc/<pid>/environ for life, where every child can
# read it, and un-exporting or unsetting it later changes nothing there. So a
# script that sets RELEASE_TAKES_ACCESS_TOKEN and then sources this file, before
# anything that may start a child, with its arguments and working directory
# untouched, restarts itself when either variable is exported: the values travel
# on a pipe, the variables leave the environment, and RELEASE_ACCESS_TOKEN_FD, a
# non-secret marker, names the pipe. The new shell starts without BASH_ENV or
# PS4, and a token both exported and named by the marker is a setup error. A
# script that does not opt in is never restarted, since the restart replays the
# arguments it sees at this point.
# The restarted script reads the values into CF_ACCESS_CLIENT_ID and
# CF_ACCESS_CLIENT_SECRET, unexported, closes the pipe, and clears the marker.
# delegate_to_subscript --with-access-token hands them to the smoke on a pipe the
# same way. The call below sits ahead of release.env, which is repo-owned code,
# and every expansion of a value runs with xtrace and allexport off.
#
# A repo-owned orchestrator that assigns the token itself runs `set +a` first and
# un-exports every name it stores the value under.

# access_token_exported: true when either Access variable is in the environment
# that children of this shell would get.
access_token_exported() {
  local exported
  # compgen exits 1 when no exported name matches, which is the common case.
  exported=$(compgen -e -- CF_ACCESS_CLIENT_) || exported=""
  exported=" ${exported//$'\n'/ } "
  [[ "$exported" == *" CF_ACCESS_CLIENT_ID "* || "$exported" == *" CF_ACCESS_CLIENT_SECRET "* ]]
}

# take_access_token "$@": restarts the calling script when the token is exported,
# reads it from the pipe the marker names otherwise, and does nothing with neither.
take_access_token() {
  local - flags=$- fd id secret problem="" xtrace=()
  set +ax
  if access_token_exported; then
    if [[ ! -f "$0" || ! -r "$0" ]]; then
      echo "the Access token is exported to a shell that is not running a script file" >&2
      echo "fix: run the script as a file, for example: bash scripts/release/<script>.sh <args>" >&2
      exit 2
    fi
    # A second restart would hand on a new pipe and leave the first one open, and
    # a script that exports the value again on every start would never stop.
    if [[ -n "${RELEASE_ACCESS_TOKEN_FD+set}" ]]; then
      echo "the Access token is exported, and RELEASE_ACCESS_TOKEN_FD is set too" >&2
      echo "fix: unset RELEASE_ACCESS_TOKEN_FD if you set it; delete any line in this script that exports CF_ACCESS_CLIENT_ID or CF_ACCESS_CLIENT_SECRET; if preflight.sh or postflight.sh delegated here, set RELEASE_TAKES_ACCESS_TOKEN=1 in it above its _lib.sh source line" >&2
      exit 2
    fi
    [[ "$flags" != *x* ]] || xtrace=(-x)
    exec {fd}< <(printf '%s\0%s\0' "${CF_ACCESS_CLIENT_ID-}" "${CF_ACCESS_CLIENT_SECRET-}")
    echo "restarting without the Access token in the environment, so no child can read it" >&2
    # bash's own exec, so no further process starts holding the token. Under
    # execfail a failed exec returns, and the script must not go on. BASH_ENV,
    # or a `$(...)` in PS4 under xtrace, would run in the new shell with the pipe
    # open, ahead of the read.
    unset CF_ACCESS_CLIENT_ID CF_ACCESS_CLIENT_SECRET BASH_ENV PS4
    RELEASE_ACCESS_TOKEN_FD=$fd exec "$BASH" "${xtrace[@]}" "$0" "$@"
    exit 126
  fi
  [[ -n "${RELEASE_ACCESS_TOKEN_FD+set}" ]] || return 0
  fd=$RELEASE_ACCESS_TOKEN_FD
  unset RELEASE_ACCESS_TOKEN_FD
  if [[ ! "$fd" =~ ^[0-9]{1,5}$ ]]; then
    problem="RELEASE_ACCESS_TOKEN_FD is not a descriptor number"
  elif ((10#$fd < 3)) || [[ ! -p "/dev/fd/$fd" ]]; then
    problem="RELEASE_ACCESS_TOKEN_FD=$fd names no open pipe"
  fi
  if [[ -n "$problem" ]]; then
    echo "$problem" >&2
    echo "fix: unset it; to give the surface smoke the Access token, export CF_ACCESS_CLIENT_ID and CF_ACCESS_CLIENT_SECRET for the one command" >&2
    exit 2
  fi
  if ! { IFS= read -r -d '' -u "$fd" id && IFS= read -r -d '' -u "$fd" secret; }; then
    echo "the pipe RELEASE_ACCESS_TOKEN_FD names held no Access token" >&2
    echo "fix: unset it, then export CF_ACCESS_CLIENT_ID and CF_ACCESS_CLIENT_SECRET for the one command" >&2
    exit 2
  fi
  exec {fd}<&-
  [[ -z "$id" ]] || CF_ACCESS_CLIENT_ID=$id
  [[ -z "$secret" ]] || CF_ACCESS_CLIENT_SECRET=$secret
}
if [[ -n "${RELEASE_TAKES_ACCESS_TOKEN+set}" ]]; then
  unset RELEASE_TAKES_ACCESS_TOKEN
  take_access_token "$@"
fi

# Color helpers --------------------------------------------------------------

if [[ -t 1 ]]; then
  C_RED=$'\033[31m'
  C_GRN=$'\033[32m'
  C_YLW=$'\033[33m'
  C_RST=$'\033[0m'
  C_BLD=$'\033[1m'
else
  C_RED='' C_GRN='' C_YLW='' C_RST='' C_BLD=''
fi
readonly C_RED C_GRN C_YLW C_RST C_BLD

# Gate counters and emitters -------------------------------------------------

PASS_COUNT=0
FAIL_COUNT=0
SKIP_COUNT=0

gate_pass() {
  printf "  %s✓%s %s\n" "$C_GRN" "$C_RST" "$1"
  PASS_COUNT=$((PASS_COUNT + 1))
}
# gate_fail <name> <detail> [fix]: the fix prints on its own `fix:` line, the one
# a headless caller acts on.
gate_fail() {
  printf "  %s✗%s %s\n    %s\n" "$C_RED" "$C_RST" "$1" "${2:-}"
  [[ -z "${3:-}" ]] || printf "    fix: %s\n" "$3"
  FAIL_COUNT=$((FAIL_COUNT + 1))
}
gate_skip() {
  printf "  %s⊝%s %s: %s\n" "$C_YLW" "$C_RST" "$1" "${2:-not yet ready}"
  SKIP_COUNT=$((SKIP_COUNT + 1))
}
header() { printf "\n%s== %s ==%s\n" "$C_BLD" "$1" "$C_RST"; }

# Renders a newline-separated path list as gate detail: the count first, then
# the paths. A gate that printed a bare `head -N` told the operator neither how
# many there were nor that the list was cut, so a release deliberately
# diverging from dev read as three stray files instead of sixteen.
#
# Args: $1 newline-separated list; $2 optional cap (default 20).
count_and_list() {
  local list=$1 cap=${2:-20} n shown remainder
  n=$(printf '%s\n' "$list" | grep -c . || true)
  shown=$(printf '%s\n' "$list" | grep . | head -"$cap" | tr '\n' ' ')
  remainder=$((n - cap))
  if [[ "$remainder" -gt 0 ]]; then
    printf '%s file(s): %s(+%s more)' "$n" "$shown" "$remainder"
  else
    printf '%s file(s): %s' "$n" "$shown"
  fi
}

# Release package ------------------------------------------------------------

# Release tags this fleet cuts: `vX.Y.Z`; a site's deploy stamp
# `v<base>.<epoch>-g<sha7>` (site-version.sh); or a bare CalVer `YYYY.MM.DD[.N]`
# for a repo that releases by date. The globs select tags for git, and `v[0-9]*`
# covers the stamp; the regex checks a version argument. drift.sh and
# sync-dev-after-release.sh both read these.
# shellcheck disable=SC2034  # read by the scripts that source this file
readonly RELEASE_TAG_GLOBS=('v[0-9]*' '[0-9][0-9][0-9][0-9].[0-9][0-9].[0-9][0-9]*')
# shellcheck disable=SC2034  # read by the scripts that source this file
readonly RELEASE_TAG_RE='^(v[0-9]+\.[0-9]+\.[0-9]+(-g[0-9a-f]{7})?|[0-9]{4}\.[0-9]{2}\.[0-9]{2}(\.[0-9]+)?)$'

# Per-repo release configuration, sourced when present. preflight, postflight
# and sync-dev are three separate entry points, so a value declared in one of
# them is missing from the other two; this file is the one place all three read.
# A single-package repo ships none and needs none.
_release_flags=$-
# shellcheck source=/dev/null
[[ -f "${BASH_SOURCE[0]%/*}/release.env" ]] && . "${BASH_SOURCE[0]%/*}/release.env"
# A shell holding the Access token keeps allexport off, or a copy of a value
# would be exported to every child, and release.env cannot turn xtrace on in it.
if [[ -n "${CF_ACCESS_CLIENT_ID+set}${CF_ACCESS_CLIENT_SECRET+set}" ]]; then
  set +a
  [[ "$_release_flags" == *x* ]] || set +x
fi
unset _release_flags

# The manifest whose `[package]` version a `vX.Y.Z` tag names. A single-package
# repo carries it at the root. A workspace root is a virtual manifest with no
# version of its own, so the crate the tag releases is the carrier and
# release.env names it.
RELEASE_MANIFEST="${RELEASE_MANIFEST:-Cargo.toml}"

# Auto-detects rather than trusting RELEASE_MANIFEST blindly: a root manifest
# with a [package] table is the carrier whatever the variable says, so a
# single-package repo cannot be misconfigured into reading the wrong file.
release_manifest() {
  if grep -q '^\[package\]' Cargo.toml 2>/dev/null; then
    echo Cargo.toml
  else
    echo "$RELEASE_MANIFEST"
  fi
}

# The changelog the release notes are cut from. A workspace member keeps its
# own beside its manifest, so this is not always the repository root's.
release_changelog() {
  echo "${RELEASE_CHANGELOG:-CHANGELOG.md}"
}

# The `[package] version` the tag must match. Empty, not a failure, when the
# manifest has no version line, so a `set -euo pipefail` caller can test for it.
project_version() {
  grep -m1 '^version = ' "$(release_manifest)" | sed -E 's/^version = "(.*)"/\1/' || true
}

# The changelog a workspace member keeps, from its
# `[package.metadata.changelog]` table: the table generate-changelog.py writes
# from, so a script that verifies a changelog looks where it was written. Empty
# when the member declares none or cargo cannot answer.
crate_changelog_path() {
  local crate="$1"
  have_bin cargo && have_bin jaq || return 0
  # shellcheck disable=SC2016  # $c is a jaq binding, not a shell var
  cargo metadata --format-version 1 --no-deps 2>/dev/null \
    | jaq -r --arg c "$crate" \
      '.packages[] | select(.name == $c) | .metadata.changelog.changelog // empty' 2>/dev/null || true
}

# Every member's declared changelog, one per line, from the same table.
crate_changelog_paths() {
  have_bin cargo && have_bin jaq || return 0
  cargo metadata --format-version 1 --no-deps 2>/dev/null \
    | jaq -r '.packages[] | .metadata.changelog.changelog // empty' 2>/dev/null || true
}

# Each publishable workspace member other than the release package, one per
# line as name, manifest, tag prefix, changelog and version, tab-separated,
# with both paths relative to the repository root. The tag prefix and the
# changelog come from the member's [package.metadata.changelog] table with the
# defaults generate-changelog.py applies, `<name>-v` and the file beside the
# manifest, so every release script names a member's tag line the same way.
# `publish = false` reads back as an empty registry list. Empty when cargo or
# jaq is missing. Run from the repository root.
release_members() {
  have_bin cargo && have_bin jaq || return 0
  local release
  release=$(project_crate 2>/dev/null || true)
  # shellcheck disable=SC2016  # $logical, $physical and $release are jaq bindings
  cargo metadata --format-version 1 --no-deps 2>/dev/null \
    | jaq -r --arg logical "$PWD/" --arg physical "$(pwd -P)/" --arg release "$release" '
      .packages[]
      | select(.publish != [] and .name != $release)
      | (.manifest_path | ltrimstr($physical) | ltrimstr($logical)) as $manifest
      | ($manifest | rtrimstr("Cargo.toml")) as $dir
      | [.name, $manifest,
         (.metadata.changelog.tag_prefix // "\(.name)-v"),
         (.metadata.changelog.changelog // "\($dir)CHANGELOG.md"),
         .version]
      | @tsv' 2>/dev/null || true
}

# The generate-changelog.py arguments that select the release package's own
# changelog: `--crate <name>` when the release manifest is a workspace
# member's, nothing for a single-package repo. A workspace root's changelog
# routes to the members' and the generator refuses to write it, so every
# script that regenerates the release changelog passes these.
changelog_crate_args() {
  local crate
  [[ "$(release_manifest)" != "Cargo.toml" ]] || return 0
  crate=$(project_crate 2>/dev/null || true)
  if [[ -n "$crate" ]]; then
    printf -- '--crate %s\n' "$crate"
  fi
}

# The `[package] name` of the release package.
project_crate() {
  awk '
    /^\[package\]/ { in_pkg = 1; next }
    /^\[/          { in_pkg = 0 }
    in_pkg && /^name = / { sub(/^name = "/, ""); sub(/".*/, ""); print; exit }
  ' "$(release_manifest)"
}

# The newest tag on one release line: `v` for the binary's, a member's declared
# tag_prefix for a library's. Every line's tags sort into one list, where
# `<crate>-vX.Y.Z` sorts after `vX.Y.Z` and would name the wrong crate, so the
# pattern is anchored to the prefix followed by a digit.
last_tag_on_line() {
  git tag --list "${1}[0-9]*" --sort=-version:refname | head -n 1
}

# The newest tag on the binary's `vX.Y.Z` line.
last_release_tag() {
  last_tag_on_line v
}

# Seconds since the epoch for a YYYY-MM-DD date, on GNU and BSD alike. GNU date
# parses a free-form date with -d; BSD date rejects -d outright and wants -j
# with an explicit input format. Try GNU first, since a Linux CI runner is the
# common case, and fall back rather than probing for a version string.
epoch_of_date() {
  date -d "$1" +%s 2>/dev/null || date -j -f "%Y-%m-%d" "$1" +%s 2>/dev/null
}

# A script's own header comment block, rendered as help text: every line after
# the shebang up to the first line that is not a comment, with the leading `# `
# stripped. Reading the block's extent means a header can grow without anyone
# remembering to widen a line range.
#
# awk, not `sed -n '/^[^#]/q;2,$p'`: BSD and GNU sed disagree about `q` inside a
# range, and this form needs no flag either dialect argues over.
print_usage_header() {
  awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${1:-$0}"
}

# usage_error <message> <fix>: an argument loop's refusal. Both lines go to
# stderr and the script exits 2, a usage error.
usage_error() {
  printf '%s\nfix: %s\n' "$1" "$2" >&2
  exit 2
}

# require_value <flag> <$#> [next]: refuses a value flag that ends the argument
# list, or whose next word is another flag.
require_value() {
  local fix="pass a value after $1; this script's --help describes it"
  (($2 >= 2)) || usage_error "$1 needs a value" "$fix"
  [[ "${3-}" != -?* ]] || usage_error "$1 needs a value, got the flag $3" "$fix"
}

# Semver helpers -------------------------------------------------------------

# Which bump a version claims over a baseline tag's version, for the release
# type cargo-semver-checks validates against: the release manifest's version by
# default, or the version given second, which is how a workspace member on its
# own tag line is read. Compares versions rather than guessing from commit
# markers: a break reaches the branch whether or not its commit carried a `!`
# marker, so the version is the only honest statement of what a release claims
# to be.
#
# Rust-only, and callers gate on Cargo.toml themselves.
semver_release_type() {
  local baseline="${1#v}" current
  if [[ $# -ge 2 ]]; then
    current=$2
  else
    current=$(project_version)
  fi
  # An unresolved version must not reach the comparison below. Empty, it
  # differs from every baseline major and returns `major`, which is the one
  # answer that lets cargo-semver-checks accept any break at all: the gate
  # would report green while validating nothing. A virtual workspace root with
  # RELEASE_MANIFEST left at its default lands exactly here.
  if [[ -z "$current" ]]; then
    echo "no version in $(release_manifest); set RELEASE_MANIFEST to the crate the tag releases" >&2
    return 1
  fi
  local b_major="${baseline%%.*}" c_major="${current%%.*}"
  local b_rest="${baseline#*.}" c_rest="${current#*.}"
  local b_minor="${b_rest%%.*}" c_minor="${c_rest%%.*}"
  local b_patch="${b_rest#*.}" c_patch="${c_rest#*.}"
  b_patch="${b_patch%%[-+]*}"
  c_patch="${c_patch%%[-+]*}"
  # Before 1.0 each position shifts one place up, as Cargo's compatibility
  # rules and cargo-semver-checks' own version-derived type read it: a 0.y
  # middle change is the breaking one, a 0.y last-number change is a minor,
  # and every 0.0.z change breaks. An explicit --release-type is applied as
  # given, so passing `minor` for 0.4 -> 0.5 would fail a break the version
  # legitimately announces.
  if [[ "$c_major" != "$b_major" ]]; then
    echo major
  elif [[ "$c_major" == 0 && "$c_minor" == 0 ]]; then
    if [[ "$c_patch" != "$b_patch" ]]; then echo major; else echo patch; fi
  elif [[ "$c_major" == 0 ]]; then
    if [[ "$c_minor" != "$b_minor" ]]; then
      echo major
    elif [[ "$c_patch" != "$b_patch" ]]; then
      echo minor
    else
      echo patch
    fi
  elif [[ "$c_minor" != "$b_minor" ]]; then
    echo minor
  else
    echo patch
  fi
}

# Dependency checks ----------------------------------------------------------

require_bin() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "missing dependency: $1" >&2
    exit 2
  }
}

have_bin() {
  command -v "$1" >/dev/null 2>&1
}

# 1Password helpers (read-only) ----------------------------------------------
#
# Reads from the secrets-dev vault via the 1password skill's read_field.sh,
# which passes the skill's default vault (secrets-dev, set in the skill's
# scripts/_defaults.sh) and applies the brettdavies naming/tagging conventions;
# calling `op read` directly would bypass those. Set OP_SERVICE_ACCOUNT_TOKEN in
# the environment (or use a service-account-bound shell) before invoking. Asks
# read_field.sh for the one field `$2` of item `$1`. Prints no value and returns
# 1 if the skill isn't installed or read_field.sh fails (no such item or field);
# read_field.sh's one-line reason reaches stderr, and a value reaches stdout
# alone. A caller under `set -e` writes `|| true` and then gates on
# `[[ -n "$value" ]]` to SKIP cleanly.
#
# Example: dev_bearer=$(read_1p "<APP-NAME>" credential || true)

readonly OP_SKILL="${OP_SKILL:-$HOME/.claude/skills/1password/scripts}"

read_1p() {
  [[ -x "$OP_SKILL/read_field.sh" ]] || return 1
  "$OP_SKILL/read_field.sh" "$1" "$2"
}

# Final summary --------------------------------------------------------------
#
# Callers that suppress (sub-scripts invoked with --result-file by the
# delegate_to_subscript helper) write counters to the result file instead and
# skip the colored summary line.

print_summary() {
  printf "\n%sSummary:%s  %s%d passed%s  %s%d failed%s  %s%d skipped%s\n" \
    "$C_BLD" "$C_RST" "$C_GRN" "$PASS_COUNT" "$C_RST" \
    "$C_RED" "$FAIL_COUNT" "$C_RST" "$C_YLW" "$SKIP_COUNT" "$C_RST"
}

# Sub-script delegation ------------------------------------------------------
#
# Runs a sub-script with --result-file pointing at a tmp file and aggregates
# its PASS/FAIL/SKIP counters into the parent's. The sub-script must accept
# --result-file PATH and write three space-separated integers to PATH at exit.
# A sub-script using this contract sources _lib.sh, runs its gates, and ends
# with:
#
#   if [[ -n "$RESULT_FILE" ]]; then
#       printf "%d %d %d\n" "$PASS_COUNT" "$FAIL_COUNT" "$SKIP_COUNT" > "$RESULT_FILE"
#   else
#       print_summary
#   fi
#
# A gate that never ran must not read as a pass, and neither must one that died
# partway or examined nothing. Each of these adds one failure: a script that is
# missing or not executable, a result that is not three integers or that records
# no pass and no failure, and a non-zero exit whose result records no failure
# (killed, usage error, setup error). A sub-script that reports its own failures
# adds exactly those, and the parent decides pass/fail from its aggregated counters
# after every gate runs.
#
# The orchestrators hold the Access service token out of their environment, so
# no child inherits it. --with-access-token hands it to this sub-script alone, on
# a pipe the sub-script reads through take_access_token, so it is in no
# environment and `bash -x` prints no value, and starts it without BASH_ENV or
# PS4, which could run code ahead of it with the pipe open. While a token is set,
# a sub-script with no line that begins RELEASE_TAKES_ACCESS_TOKEN= above the line
# that sources this file, or that may start a child before that source (see
# line_before_lib), fails the gate, since it would hold the pipe open for that
# child. So does a caller that still exports the token, which never opted in.
#
# Usage:
#   delegate_to_subscript [--with-access-token] <script> <args...>

# subscript_runnable <script>: fails the gate when the script cannot run. A caller
# with its own skips checks this first, so a skip cannot hide a broken script.
subscript_runnable() {
  [[ -x "$1" && ! -d "$1" ]] && return 0
  if [[ ! -e "$1" && ! -L "$1" ]]; then
    gate_fail "$1" "missing, so this gate never ran" "restore it from github-repo-setup's templates/scripts/release/"
  else
    gate_fail "$1" "present but not runnable, so this gate never ran" "chmod +x it, or replace it with github-repo-setup's templates/scripts/release/ copy"
  fi
  return 1
}

# line_before_lib <script-text>: succeeds when a line that begins
# RELEASE_TAKES_ACCESS_TOKEN= and then the line that sources _lib.sh come before
# anything that may start a child. It returns 2 when the source line has no such
# line above it, since _lib.sh reads the opt-in only while being sourced, and 3,
# printing the line, when the first _lib.sh sourced may not be the script's own
# sibling. Otherwise it returns 1 and prints the first line that may start a
# child or undo the opt-in, or nothing when no line sources a _lib.sh. Ahead of
# the source it allows only what the shell runs itself: comments, set with option
# flags, shopt, ulimit, umask, unset, assignments, a `[[ ]] || NAME=value` guard,
# and `{ set +x; } 2>/dev/null`, none with a `$(`, a backtick, a process
# substitution, a carriage return or a trailing backslash, which would join the
# next line to it. The source line names _lib.sh by ${0%/*}, ${BASH_SOURCE[0]%/*}
# or a RELEASE_DIR set from one of them, and carries at most `|| exit N` or a
# comment. It catches an honest mistake, not a script written to get past it,
# which can read the token anyway.
line_before_lib() {
  local line value assign command guard trace allowed opted=0 own_dir=0
  value='("[^"]*"|'\''[^'\'']*'\''|[^][:space:]"'\'';&|<>()#])'
  assign="((export|readonly|declare|local)[[:space:]]+(-[a-zA-Z]+[[:space:]]+)?)?[A-Za-z_][A-Za-z0-9_]*=($value|[#[])*"
  command="(set([[:space:]]+([-+][A-Za-z]*o[[:space:]]+[a-z]+|[-+][A-Za-z]+))+|(shopt|ulimit|umask|unset)([[:space:]]+($value|[[])+)*)"
  guard="\[\[([^]]|\][^]])*\]\][[:space:]]*(\|\||&&)[[:space:]]*$assign"
  trace='\{[[:space:]]*set[[:space:]]+[-+][a-z]+;[[:space:]]*\}([[:space:]]*2>/dev/null)?'
  allowed="^[[:space:]]*($command|$assign|$guard|$trace)[[:space:]]*(#.*)?\$"
  local opaque='\$\(|`|[<>]\(|@P\}|\\$|'$'\r'
  # One word whose file name is _lib.sh, quoted whole, in part, or not at all.
  local word='((("[^"]*"|[^][:space:]"'\'';&|<>()#])*/)?_lib\.sh|"([^"]*/)?_lib\.sh"|'\''([^'\'']*/)?_lib\.sh'\'')'
  local after='([[:space:]]*\|\|[[:space:]]*(exit|return)([[:space:]]+[0-9]+)?)?([[:space:]]+#.*)?[[:space:]]*$'
  local source_lib="^[[:space:]]*(\.|source)[[:space:]]+$word$after"
  # The script's own directory, and the two ways a source line can name it.
  local own='[$]\{(0|BASH_SOURCE(\[0\])?)%/\*\}'
  local by_path="^[[:space:]]*(\.|source)[[:space:]]+\"?$own\"?/_lib\.sh\"?([[:space:]]|\$)"
  local by_dir='^[[:space:]]*(\.|source)[[:space:]]+"?[$](\{RELEASE_DIR\}|RELEASE_DIR)"?/_lib\.sh"?([[:space:]]|$)'
  local dir_set="^[[:space:]]*RELEASE_DIR=\"?$own\"?[[:space:]]*(#.*)?\$"
  local dir_changed='RELEASE_DIR\+?=|unset[^#]*RELEASE_DIR'
  local dir_guard='\|\|[[:space:]]*RELEASE_DIR=\.[[:space:]]*(#.*)?$'
  local opt_out='unset[^#]*RELEASE_TAKES_ACCESS_TOKEN'
  while IFS= read -r line; do
    [[ ! "$line" =~ ^[[:space:]]*(#|$) ]] || continue
    if [[ ! "$line" =~ $opaque ]]; then
      if [[ "$line" =~ $source_lib ]]; then
        [[ "$line" =~ $by_path ]] || { ((own_dir)) && [[ "$line" =~ $by_dir ]]; } || {
          printf '%s' "$line"
          return 3
        }
        ((opted)) || return 2
        return 0
      fi
      if [[ "$line" =~ $allowed && ! "$line" =~ $opt_out ]]; then
        [[ ! "$line" =~ ^[[:space:]]*RELEASE_TAKES_ACCESS_TOKEN= ]] || opted=1
        if [[ "$line" =~ $dir_set ]]; then
          own_dir=1
        elif [[ "$line" =~ $dir_changed && ! "$line" =~ $dir_guard ]]; then
          own_dir=0
        fi
        continue
      fi
    fi
    printf '%s' "$line"
    return 1
  done <<<"$1"
  return 1
}

delegate_to_subscript() {
  local with_access_token=0
  if [[ "$1" == --with-access-token ]]; then
    with_access_token=1
    shift
  fi
  local script="$1"
  shift
  subscript_runnable "$script" || return 0
  # The pipe holding the token stays open, for every child, in a script that never
  # reads it, and only a script that opts in to take_access_token does.
  if ((with_access_token)) && [[ -n "${CF_ACCESS_CLIENT_ID+set}${CF_ACCESS_CLIENT_SECRET+set}" ]]; then
    if [[ ! -r "$script" ]]; then
      gate_fail "$script" "not readable, so this gate cannot tell whether it takes the Access token from a pipe" "chmod u+r it, then rerun"
      return 0
    fi
    local script_text problem="" early="" remedy order=0
    remedy="hand-merge the opt-in from github-repo-setup's templates/scripts/release/surface-smoke.sh, keeping this project's gate bodies (RELEASE_TAKES_ACCESS_TOKEN=1 on a line of its own, then . \"\${0%/*}/_lib.sh\")"
    script_text=$'\n'"$(<"$script")"
    early=$(line_before_lib "$script_text") || order=$?
    if [[ ! "$script_text" =~ $'\n'[[:space:]]*RELEASE_TAKES_ACCESS_TOKEN= ]]; then
      problem="has no line that begins RELEASE_TAKES_ACCESS_TOKEN=, so it would hold the token open for every child it starts"
    elif ((order == 2)); then
      problem="sets RELEASE_TAKES_ACCESS_TOKEN only below the line that sources _lib.sh, so it would hold the token open for every child it starts"
      remedy="move the RELEASE_TAKES_ACCESS_TOKEN= line above the line that sources _lib.sh in $script"
    elif ((order == 3)); then
      problem="sources \`$early\`, and the gate cannot tell that this is the _lib.sh beside it, the one that takes the token"
      remedy="make . \"\${0%/*}/_lib.sh\" the first line in $script that sources a _lib.sh"
    elif ((order)); then
      case "$early" in
        "") problem="never sources _lib.sh, so it would hold the token open for every child it starts" ;;
        *dirname*)
          problem="starts dirname before it sources _lib.sh, and that child could read the token"
          if [[ "$early" == *_lib.sh* ]]; then
            remedy="replace \`$early\` in $script with . \"\${0%/*}/_lib.sh\", with RELEASE_TAKES_ACCESS_TOKEN=1 on a line of its own above it"
          else
            remedy="move \`$early\` below the . \"\${0%/*}/_lib.sh\" line in $script"
          fi
          ;;
        *$'\r'*)
          problem="ends a line with a carriage return ahead of the source of _lib.sh, so bash cannot run that line as written"
          remedy="save $script with LF line endings, so the line that sources _lib.sh runs"
          ;;
        *unset*RELEASE_TAKES_ACCESS_TOKEN*)
          problem="unsets RELEASE_TAKES_ACCESS_TOKEN before it sources _lib.sh, so it would hold the token open for every child it starts"
          remedy="delete the \`$early\` line above the line that sources _lib.sh in $script"
          ;;
        *\\)
          problem="continues \`$early\` onto the next line before it sources _lib.sh, where the gate cannot read the command"
          remedy="join that command onto one line, and move it below the line that sources _lib.sh in $script"
          ;;
        *)
          problem="runs \`$early\` before it sources _lib.sh, where the gate cannot tell that it starts no child"
          remedy="move \`$early\` below the . \"\${0%/*}/_lib.sh\" line in $script (add that line if it is missing)"
          ;;
      esac
    fi
    if [[ -z "$problem" ]] && access_token_exported; then
      problem="not started: $0 still exports the Access token, so every child of $0 can read it"
      remedy="set RELEASE_TAKES_ACCESS_TOKEN=1 above the line that sources _lib.sh in $0, and delete any line there that exports either variable"
    fi
    if [[ -n "$problem" ]]; then
      gate_fail "$script" "$problem" "$remedy, then rerun; to run without the token meanwhile, unset CF_ACCESS_CLIENT_ID and CF_ACCESS_CLIENT_SECRET"
      return 0
    fi
  fi
  local result_file result status=0 how fix fd
  result_file=$(mktemp)
  (
    if ((with_access_token)) && [[ -n "${CF_ACCESS_CLIENT_ID+set}${CF_ACCESS_CLIENT_SECRET+set}" ]]; then
      set +x
      unset BASH_ENV PS4
      exec {fd}< <(printf '%s\0%s\0' "${CF_ACCESS_CLIENT_ID-}" "${CF_ACCESS_CLIENT_SECRET-}")
      RELEASE_ACCESS_TOKEN_FD=$fd exec "$script" "$@" --result-file "$result_file"
      exit 126
    fi
    exec "$script" "$@" --result-file "$result_file"
  ) || status=$?
  result=$(<"$result_file")
  rm -f "$result_file"
  how="exited $status"
  ((status != 2)) || how="exited 2 (a setup error)"
  ((status <= 128)) || how="killed by signal $((status - 128))"
  fix="rerun it alone and fix what it reports: $script${*:+ $*}"
  # The match keeps the file's text out of arithmetic, which would run any
  # command substitution it held.
  if [[ ! "$result" =~ ^([0-9]+)\ ([0-9]+)\ ([0-9]+)$ ]]; then
    gate_fail "$script" "$how without a '<pass> <fail> <skip>' result, so this gate never finished" "$fix"
    return
  fi
  local p="$((10#${BASH_REMATCH[1]}))" f="$((10#${BASH_REMATCH[2]}))" s="$((10#${BASH_REMATCH[3]}))"
  PASS_COUNT=$((PASS_COUNT + p))
  FAIL_COUNT=$((FAIL_COUNT + f))
  SKIP_COUNT=$((SKIP_COUNT + s))
  if ((p + f == 0)); then
    if ((s == 0)); then
      gate_fail "$script" "$how and ran no gates, so it examined nothing" "$fix"
    else
      gate_fail "$script" "$how and skipped every gate, so it examined nothing" "give it a gate that can pass or fail, or clear the skip reasons above, then rerun: $script${*:+ $*}"
    fi
  elif ((status != 0 && f == 0)); then
    gate_fail "$script" "$how, but its result records no failure" "$fix"
  fi
}

# skip_unvendored <script>: under `all`, an optional delegated gate whose script
# the repo does not ship skips with its reason, and the caller returns. Asked for
# by name, the gate goes on to fail. A broken symlink is not absent: it fails too.
skip_unvendored() {
  [[ "${SUBCMD:-}" == all && ! -e "$1" && ! -L "$1" ]] || return 1
  gate_skip "${1##*/}" "not vendored (optional; a repo without this surface ships none)"
}

# skip_or_fail <name> <detail> <fix>: a gate that cannot run here skips under
# `all`. Asked for by name it was asked for a verdict, so it fails.
skip_or_fail() {
  if [[ "${SUBCMD:-}" == all ]]; then
    gate_skip "$1" "$2"
  else
    gate_fail "$1" "$2" "$3"
  fi
}

# repo_declares_surface: true when any env names a deployed URL, so the repo has a
# surface and its smoke script is not optional. The target is a separate question.
repo_declares_surface() {
  [[ -n "${STAGING_URL:-}${STAGING_URL_DEFAULT:-}${PROD_URL:-}${PROD_URL_DEFAULT:-}" ]]
}

# surface_reachable <url>: true when the URL gives any HTTP answer, which is why
# there is no -f: a gated host answers a token-less request 401 or 403, and a surface
# with no route at / answers 404. Its 10 seconds match gate_transport's, so a server
# slow on its first request is not read as down. No DNS, a refused connection, or a
# timeout (curl 6, 7, 28) is a deploy still coming up or a server not started, so
# skip_or_fail decides. Any other curl failure, such as a TLS error, means something
# answered wrongly, and always fails.
surface_reachable() {
  local rc=0
  curl -q -g -sS -o /dev/null --max-time 10 "$1/" 2>/dev/null || rc=$?
  case "$rc" in
    0) return 0 ;;
    6 | 7 | 28)
      skip_or_fail "surface-smoke" "$1 gave no answer (curl exit $rc): a deploy still in flight, or a server not running" "start the server or wait for the deploy, then rerun"
      ;;
    *)
      gate_fail "surface-smoke" "$1 failed before any HTTP answer (curl exit $rc), so the smoke never ran" "run curl -q -g -sS -o /dev/null $1/ and fix what it reports"
      ;;
  esac
  return 1
}

# SMOKE_HOME seeding ---------------------------------------------------------
#
# Smoke gates that exercise the project's CLI against a live external service
# need an isolated $HOME so the dev machine's real config / token store is
# never touched. `shred -u` overwrites bytes before unlinking the tempdir on
# exit (closes the exfil window for cred recovery off the FS, backups, or the
# trash bin). Refuses a path that does not resolve to somewhere below /tmp or
# $HOME, a path-typo guardrail (mirrors the 1Password skill's stage_secret.sh
# contract).
#
# Callers source _lib.sh, set SMOKE_HOME via mktemp inside their seed function,
# and the EXIT trap handles cleanup. cleanup_smoke shreds whatever SMOKE_HOME
# names, so a caller sets it only to a home it made; preflight.sh's trap calls it
# only for a home ensure_smoke_home seeded. A seeded home that is refused stays on
# disk: one whose path is relative, as a relative TMPDIR makes it, or resolves
# outside /tmp and $HOME, as a TMPDIR that links out of $HOME does. Set
# NO_CLEANUP=1 to skip the shred (useful for debugging the seeded state after a
# failed gate).

SMOKE_HOME="${SMOKE_HOME:-}"
NO_CLEANUP="${NO_CLEANUP:-0}"

# physical_dir PATH: the directory PATH names with every symlink resolved.
physical_dir() (
  cd -P -- "$1" 2>/dev/null && pwd -P
)

# True when the resolved directory $1 lies below the resolved /tmp or $HOME. A
# root is ignored unless it is absolute and names the same directory as its
# resolved form, and unless it is not /: an empty or relative $HOME would stand
# for the working directory, one ending in a newline for its sibling, and / for
# everything, including //path, since pwd -P keeps a leading //.
shred_allows() {
  local root resolved_root
  for root in /tmp "${HOME:-}"; do
    [[ "$root" == /* ]] || continue
    resolved_root="$(physical_dir "$root")" || continue
    [[ "$resolved_root" != / && "$resolved_root" -ef "$root" ]] || continue
    [[ "$1" == "$resolved_root"/* ]] && return 0
  done
  return 1
}

shred_tmpdir() {
  local dir="$1" resolved
  [[ -n "$dir" && -d "$dir" ]] || return 0
  resolved="$(physical_dir "$dir")" || resolved=""
  # A relative path names whatever the working directory is, and a typo that
  # empties a variable ends in ".". Command substitution drops trailing newlines,
  # so a directory named "x<newline>" resolves to its sibling "x", and a symlink
  # "x" to it resolves to the link itself, which find does not walk: the resolved
  # path must be a real directory and the one given. GNU find does not follow a
  # symlinked starting point, so the resolved path is what it walks.
  if [[ "$dir" != /* || -L "$resolved" || ! "$resolved" -ef "$dir" ]] || ! shred_allows "$resolved"; then
    echo "refusing to shred outside /tmp or \$HOME: $dir" >&2
    return 1
  fi
  dir="$resolved"
  if command -v shred >/dev/null 2>&1; then
    find "$dir" -type f -exec shred -u {} + 2>/dev/null || true
  else
    # `wc -c`, not `stat -c%s`: the stat flag is GNU-only and BSD stat rejects
    # it, which left `count=` empty, made dd a no-op under 2>/dev/null, and
    # silently downgraded the overwrite to a plain delete on every BSD host.
    find "$dir" -type f -exec sh -c '
      for f; do
        n=$(wc -c <"$f" | tr -d "[:space:]")
        dd if=/dev/urandom of="$f" bs=1 count="$n" conv=notrunc 2>/dev/null
        rm -f "$f"
      done' _ {} +
  fi
  find "$dir" -depth -type d -exec rmdir {} + 2>/dev/null || true
}

cleanup_smoke() {
  [[ "$NO_CLEANUP" -eq 0 && -n "$SMOKE_HOME" && -d "$SMOKE_HOME" ]] || return 0
  shred_tmpdir "$SMOKE_HOME"
}
