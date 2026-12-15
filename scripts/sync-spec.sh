#!/usr/bin/env bash
# Vendor the agent-native CLI spec into src/principles/spec/.
#
# The spec lives in brettdavies/agentnative-site under src/data/spec/. The
# script reads VERSION, CHANGELOG.md, principles/p*-*.md,
# principles/scoring.md, and principles/flag-names.md from there into
# src/principles/spec/. build.rs parses the principle files into the
# REQUIREMENTS slice `anc audit` grades against; scoring.md (the scorecard's
# formula authority) and flag-names.md (the flag-name reading rule) are
# reference-only. A ref that predates flag-names.md has none, and the script
# vendors the rest without it.
#
# Default ref: the site's latest release tag, the v<base>.<epoch>-g<sha7>
# stamp each production release cuts. The tag is immutable and names what
# anc.dev serves. --ref or SPEC_REF reads any branch, tag, or commit SHA
# instead. Every run prints the ref and its short SHA; record both in the PR
# body that carries the vendored files.
#
# Transport: `gh api` against the GitHub REST contents endpoint, one file per
# request, so branches, tags, and SHAs take the same path. Requires `gh`
# authenticated against github.com. Every file lands in a temporary
# directory first and is copied into src/principles/spec/ only once all of
# them have arrived, so a failed run leaves the vendored tree as it was.
#
# Failures:
#   - A ref GitHub answers 404 or 422 for exits 1, naming the ref and the
#     latest release tag. It never falls back to the local checkout.
#   - A ref that carries no src/data/spec/VERSION exits 1 before writing
#     any file.
#   - A transport or auth failure before the first file arrives falls back
#     to the local site checkout (SPEC_ROOT), read through `git show`. A
#     failure after the first file exits 1.
#
# Usage:
#   scripts/sync-spec.sh                       # latest release tag (default)
#   scripts/sync-spec.sh --ref dev             # HEAD of the site's dev branch
#   scripts/sync-spec.sh --ref <tag|sha>       # a specific tag or commit
#   SPEC_REF=dev scripts/sync-spec.sh          # env-var form of --ref
#   SPEC_ROOT=/path/to/agentnative-site scripts/sync-spec.sh
#
# Flags:
#   --ref <git-ref>  Branch, tag, or commit SHA to vendor. Wins over SPEC_REF.
#   -h, --help       Print this header.
#
# Env vars:
#   SPEC_REF         Same as --ref. The flag wins on conflict.
#   SPEC_REMOTE_URL  Remote URL naming the repository; the script parses
#                    <owner>/<repo> out of it for the `gh api` calls.
#                    Default: https://github.com/brettdavies/agentnative-site.git
#   SPEC_ROOT        Local site checkout the script falls back to.
#                    Default: $HOME/dev/agentnative-site
#
# Exit codes: 0 vendored, 1 failed with the vendored tree unchanged, 2 usage.
#
# The script never deletes a file: one under src/principles/spec/ that the
# source no longer holds stays as it was, and `git status` does not show it.
# The CLI-authored README.md and .markdownlint-cli2.yaml there are never
# written.
set -euo pipefail

DEFAULT_REPO="brettdavies/agentnative-site"
SPEC_REMOTE_URL="${SPEC_REMOTE_URL:-https://github.com/$DEFAULT_REPO.git}"
SPEC_ROOT_DEFAULT="$HOME/dev/agentnative-site"
SPEC_ROOT="${SPEC_ROOT:-$SPEC_ROOT_DEFAULT}"
SPEC_REF_ENV="${SPEC_REF:-}"
SPEC_REF="$SPEC_REF_ENV"
SPEC_PREFIX="src/data/spec"
# The stamp form of RELEASE_TAG_RE in scripts/release/_lib.sh.
STAMP_TAG_RE='^v[0-9]+\.[0-9]+\.[0-9]+-g[0-9a-f]{7}$'

while [[ $# -gt 0 ]]; do
  case "$1" in
    --ref)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "error: --ref requires a value (branch, tag, or SHA)" >&2
        exit 2
      fi
      SPEC_REF="$2"
      shift 2
      ;;
    --ref=*)
      SPEC_REF="${1#--ref=}"
      if [[ -z "$SPEC_REF" ]]; then
        echo "error: --ref= requires a value (branch, tag, or SHA)" >&2
        exit 2
      fi
      shift
      ;;
    -h | --help)
      awk 'NR == 1 { next } !/^#/ { exit } { sub(/^# ?/, ""); print }' "$0"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      echo "       run \`$0 --help\` for usage" >&2
      exit 2
      ;;
  esac
done

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST_DIR="$REPO_ROOT/src/principles/spec"

# Handles https://github.com/<owner>/<repo>.git and git@github.com:<owner>/<repo>.git.
spec_repo="${SPEC_REMOTE_URL%.git}"
spec_repo="${spec_repo#*github.com[/:]}"
spec_repo="${spec_repo%/}"
if [[ -z "$spec_repo" || "$spec_repo" == "$SPEC_REMOTE_URL" || "$spec_repo" != */* ]]; then
  echo "error: could not parse owner/repo from SPEC_REMOTE_URL: $SPEC_REMOTE_URL" >&2
  echo "fix: env -u SPEC_REMOTE_URL scripts/sync-spec.sh" >&2
  exit 1
fi

# The command that reads the default repository's latest release tag, with
# whichever of this run's variables would steer it elsewhere unset.
unset_env=""
if [[ -n "$SPEC_REF_ENV" ]]; then unset_env+=" -u SPEC_REF"; fi
if [[ "$spec_repo" != "$DEFAULT_REPO" ]]; then unset_env+=" -u SPEC_REMOTE_URL"; fi
rerun="scripts/sync-spec.sh"
if [[ -n "$unset_env" ]]; then rerun="env$unset_env $rerun"; fi
elsewhere=""
if [[ "$spec_repo" != "$DEFAULT_REPO" ]]; then
  elsewhere="; the spec lives in $DEFAULT_REPO under $SPEC_PREFIX/"
fi

stage="$(mktemp -d -t agentnative-spec-sync-XXXXXX)"
cleanup() {
  if [[ -n "$stage" && -d "$stage" ]]; then
    rm -rf "$stage"
  fi
}
trap cleanup EXIT
files="$stage/spec"
mkdir -p "$files/principles"
gh_err="$stage/gh.err"
: >"$gh_err"

# fail <message> [<fix command>...]
fail() {
  echo "error: $1" >&2
  shift
  local fix
  for fix in "$@"; do
    echo "fix: $fix" >&2
  done
  exit 1
}

# gh prints an HTTP error's body on stdout and one line naming the status on
# stderr; that line is how api_missing tells a missing ref from a transport
# or auth failure.
api() { gh api "$@" 2>"$gh_err"; }
api_missing() { grep -qE '\(HTTP (404|422)\)' "$gh_err"; }
gh_line() { head -n 1 "$gh_err"; }

api_latest_tag() {
  local tags
  tags="$(api --paginate "repos/$spec_repo/git/matching-refs/tags/v" --jq '.[].ref | sub("refs/tags/"; "")')" || return 1
  grep -E "$STAMP_TAG_RE" <<<"$tags" | sort -V | tail -n 1 || true
}

local_latest_tag() {
  git -C "$SPEC_ROOT" tag --list 'v*' | grep -E "$STAMP_TAG_RE" | sort -V | tail -n 1 || true
}

tag_note() {
  if [[ -n "$1" ]]; then echo "latest release tag $1"; else echo "no release tag found"; fi
}

# fail_local <message> [<fix command>...]: a fallback failure. A SPEC_ROOT
# that is not the default may be a stale export, so its reset leads the fixes.
fail_local() {
  local message="$1"
  shift
  if [[ "$SPEC_ROOT" != "$SPEC_ROOT_DEFAULT" ]]; then
    fail "$message" "env$unset_env -u SPEC_ROOT scripts/sync-spec.sh" "$@"
  fi
  fail "$message" "$@"
}

# === Resolve the ref ====================================================
ref="$SPEC_REF"
latest=""
full_sha=""
api_ok=false

if [[ -z "$ref" ]]; then
  if latest="$(api_latest_tag)"; then
    if [[ -z "$latest" && -n "$unset_env" ]]; then
      fail "no release tag on $spec_repo matches v<base>.<epoch>-g<sha7>$elsewhere" "$rerun" "$rerun --ref dev"
    elif [[ -z "$latest" ]]; then
      fail "no release tag on $spec_repo matches v<base>.<epoch>-g<sha7>" "$rerun --ref dev"
    fi
    ref="$latest"
  elif api_missing; then
    if [[ -n "$unset_env" ]]; then
      fail "cannot read the tags of $spec_repo: $(gh_line)" "gh repo view $spec_repo" "$rerun"
    fi
    fail "cannot read the tags of $spec_repo: $(gh_line)" "gh repo view $spec_repo"
  fi
fi

if [[ -n "$ref" ]]; then
  if full_sha="$(api "repos/$spec_repo/commits/$ref" --jq '.sha')"; then
    api_ok=true
  elif api_missing; then
    if [[ -z "$latest" ]]; then latest="$(api_latest_tag)" || latest=""; fi
    fail "ref $ref not found on $spec_repo ($(tag_note "$latest"))" "$rerun" "$rerun --ref dev"
  fi
fi

# VERSION is the first file. A ref without it is refused before anything is
# written, and a transport failure on it still takes the local fallback.
if $api_ok; then
  if ! api -H "Accept: application/vnd.github.raw" \
    "repos/$spec_repo/contents/$SPEC_PREFIX/VERSION?ref=$full_sha" >"$files/VERSION"; then
    if api_missing; then
      if [[ -z "$latest" ]]; then latest="$(api_latest_tag)" || latest=""; fi
      fail "ref $ref of $spec_repo carries no $SPEC_PREFIX/VERSION ($(tag_note "$latest"))$elsewhere; nothing was written" \
        "$rerun" "$rerun --ref dev"
    fi
    api_ok=false
  fi
fi

# === Local fallback =====================================================
if $api_ok; then
  source_label="github.com:$spec_repo via gh api"
else
  root_q="$(printf '%q' "$SPEC_ROOT")"
  if [[ ! -e "$SPEC_ROOT/.git" && -e "$SPEC_ROOT" ]]; then
    fail_local "gh api failed ($(gh_line)) and SPEC_ROOT is not a git checkout: $SPEC_ROOT" "gh auth status"
  elif [[ ! -e "$SPEC_ROOT/.git" ]]; then
    fail_local "gh api failed ($(gh_line)) and SPEC_ROOT does not exist: $SPEC_ROOT" \
      "gh auth status" "git clone https://github.com/$DEFAULT_REPO.git $root_q"
  fi
  echo "warning: gh api failed ($(gh_line)); falling back to local $SPEC_ROOT" >&2
  ref="$SPEC_REF"
  latest="$(local_latest_tag)"
  if [[ -z "$ref" ]]; then
    if [[ -z "$latest" ]]; then
      fail_local "no release tag in SPEC_ROOT $SPEC_ROOT matches v<base>.<epoch>-g<sha7>" \
        "git -C $root_q fetch --tags origin"
    fi
    ref="$latest"
  fi
  if ! full_sha="$(git -C "$SPEC_ROOT" rev-parse --verify --quiet "$ref^{commit}")"; then
    fail_local "ref $ref not found in SPEC_ROOT $SPEC_ROOT ($(tag_note "$latest"))" \
      "git -C $root_q fetch --tags origin"
  fi
  if ! git -C "$SPEC_ROOT" show "$full_sha:$SPEC_PREFIX/VERSION" >"$files/VERSION" 2>/dev/null; then
    fail_local "ref $ref of SPEC_ROOT $SPEC_ROOT carries no $SPEC_PREFIX/VERSION ($(tag_note "$latest")); nothing was written" \
      "$rerun" "$rerun --ref dev"
  fi
  source_label="local $SPEC_ROOT"
fi

echo "vendoring $ref (${full_sha:0:7}) from $source_label"

# === Fetch the rest into the staging directory ==========================
retry="scripts/sync-spec.sh"
if [[ "$spec_repo" != "$DEFAULT_REPO" ]]; then retry="SPEC_REMOTE_URL=$(printf '%q' "$SPEC_REMOTE_URL") $retry"; fi
if [[ -n "$SPEC_REF" ]]; then retry+=" --ref $(printf '%q' "$SPEC_REF")"; fi

fetch_failed() {
  local why="$1"
  if $api_ok; then why+=": $(gh_line)"; fi
  fail "$why; src/principles/spec/ is unchanged" "$retry"
}

fetch() {
  if $api_ok; then
    api -H "Accept: application/vnd.github.raw" \
      "repos/$spec_repo/contents/$SPEC_PREFIX/$1?ref=$full_sha" >"$files/$1" \
      || fetch_failed "could not fetch $SPEC_PREFIX/$1 at $ref"
  else
    git -C "$SPEC_ROOT" show "$full_sha:$SPEC_PREFIX/$1" >"$files/$1" \
      || fetch_failed "could not read $SPEC_PREFIX/$1 at $ref"
  fi
}

list_principles() {
  if $api_ok; then
    api "repos/$spec_repo/contents/$SPEC_PREFIX/principles?ref=$full_sha" --jq '.[].name'
  else
    git -C "$SPEC_ROOT" ls-tree --name-only "$full_sha:$SPEC_PREFIX/principles"
  fi
}

fetch CHANGELOG.md
names="$(list_principles)" || fetch_failed "could not list $SPEC_PREFIX/principles at $ref"

# p*-*.md are the principles build.rs parses. flag-names.md is fetched only
# when listed, because a ref that predates it has none.
copied=0
flag_names=false
while IFS= read -r name; do
  case "$name" in
    p[0-9]-*.md | p[0-9][0-9]-*.md)
      fetch "principles/$name"
      copied=$((copied + 1))
      ;;
    flag-names.md)
      fetch "principles/$name"
      flag_names=true
      ;;
  esac
done <<<"$names"

if [[ "$copied" -eq 0 ]]; then
  fail "no $SPEC_PREFIX/principles/p*-*.md files at $ref; src/principles/spec/ is unchanged" "$rerun"
fi
fetch principles/scoring.md

# === Copy into place ====================================================
mkdir -p "$DEST_DIR/principles"
cp "$files/VERSION" "$files/CHANGELOG.md" "$DEST_DIR/"
cp "$files/principles/"* "$DEST_DIR/principles/"

if $flag_names; then
  echo "wrote $copied principle file(s) + scoring.md + flag-names.md to $DEST_DIR/principles"
else
  echo "wrote $copied principle file(s) + scoring.md to $DEST_DIR/principles"
  echo "note: $ref carries no principles/flag-names.md"
fi
echo "wrote VERSION + CHANGELOG.md to $DEST_DIR"
echo
echo "next: review \`git diff\` for unexpected changes, then commit."
