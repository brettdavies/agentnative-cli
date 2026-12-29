#!/usr/bin/env bash
# Canonical version: 2026.12.20 (rust)
#
# Fail a pull request whose changelog block uses a heading outside the six, or
# whose CLI surface grows while the block names no minor-or-higher section (or,
# for growth in the schemas alone, no `### Fixed` bullet), or shrinks without a
# `### Breaking changes` bullet starting "Remove".
#
# Each PR's changelog sections decide the release's version bump
# (github-repo-setup's references/versioning.md), and an addition to the
# contract is a minor. An addition filed under `### Changed`
# reads as a patch and nothing in review makes it stand out, so this compares
# the surface two trees describe:
#
#   - every command, subcommand, flag, and enumerated flag value, read from
#     completions/<BIN>.bash, which the repo's completions freshness check
#     holds equal to the clap definition;
#   - every leaf of every JSON schema under SCHEMA_DIR except `description`,
#     `title`, `$id`, and `examples`, so a new envelope key, `reason`, `action`,
#     or response field counts, and reworded prose or a versioned `$id` does not,
#     plus every key declared under `properties`, `patternProperties`, `$defs`, or
#     `definitions`. A repo without the directory compares the CLI alone;
#   - every requirement ID and audit ID in MATRIX, the coverage matrix
#     `anc emit coverage-matrix` writes and its drift check holds current. A
#     new ID needs one of the three minor-or-higher sections, as a new command
#     does, never `### Fixed`.
#
# Every `###` heading in the block must be one of the six, and no deeper or indented
# heading may appear, whether or not the surface changed: the release's generator
# files any other `###` as a patch and reads neither of the others, so a removal
# under any of them would not count as a breaking change. Growth passes when
# the block has a bullet under `### Added`, `### Deprecated`, or
# `### Breaking changes`. Growth in the schemas alone also passes with a bullet
# under `### Fixed`, a patch, for a schema catching up to output the binary
# already prints and its docs already describe; a new command, flag, or flag
# value still needs one of the three, since the completions grow only when the
# binary does. A removal passes only with a `### Breaking changes`
# bullet starting "Remove", so an unrelated bullet elsewhere cannot satisfy it. A
# rename, a retype, or a scalar that becomes a list, such as `"type": "string"`
# becoming `["string", "null"]`, reads as a removal and an addition. A new list
# item, such as `null` added to an `enum` or `"null"` added to a `type` list,
# reads as growth, the same as any new enum value. Env vars, exit codes,
# the error envelope's `reason` and `next_step.action` sets (src/json_error.rs),
# `.anc.toml` settings, and the skill install hosts have no artifact here and
# are not compared; review holds them to RELEASES.md § What the contract is.
#
# Usage:
#   check-surface-bump.sh surface <tree>
#   check-surface-bump.sh check <base-tree> <head-tree> <pr-body-file>
#   check-surface-bump.sh --help
#
# Skeleton: set the CUSTOMIZE values below for this repository. The changelog
# block is the one generate-changelog.py reads: `## Changelog`, or, when MANIFEST
# is a workspace member's, the heading its `--crate` reader returns, which needs
# cargo.
#
# Exit codes: 0 = pass, 1 = a heading outside the six, a `###` line the PR page
# and the release read differently, or the surface grew or
# shrank and the block lacks what that change needs, 2 = a usage error, a
# missing tool, or a tree the parser cannot read. Each failure names what it
# found and ends on a `fix:` line.
set -euo pipefail

# CUSTOMIZE: the binary whose completions/<BIN>.bash describes the CLI, the
# release package's manifest, the schema directory, and the coverage matrix.
readonly BIN="${SURFACE_BIN:-anc}"
readonly MANIFEST="${SURFACE_MANIFEST:-Cargo.toml}"
readonly SCHEMA_DIR="${SURFACE_SCHEMA_DIR:-schema}"
readonly MATRIX="${SURFACE_MATRIX:-coverage/matrix.json}"

readonly MINOR_OR_HIGHER='Added|Deprecated|Breaking changes'
readonly LISTED=20

# die <message> [fix]
die() {
  echo "check-surface-bump: $1" >&2
  [ -z "${2:-}" ] || echo "fix: $2" >&2
  exit 2
}

# annotate <level> <message>: an Actions annotation in CI, plain text elsewhere.
annotate() {
  if [ "${GITHUB_ACTIONS:-}" = true ]; then
    echo "::$1 title=Changelog bump::$2" >&2
  else
    echo "$1: $2" >&2
  fi
}

# Array indices become `[]` so reordering a list is not growth; everything from
# a schema is JSON-escaped so each entry stays on one line, since a key holding a
# newline would otherwise start a CI log line of its own. A declared key gets its
# own line, since one whose only leaves are annotations has no other. A leaf
# holding `false` or `null` gets a line like any other scalar, since
# `additionalProperties: false` closes an object and a `null` in an `enum` lets
# the value be null.
#
# One walk carries each node's rendered path down and skips an `examples` block
# whole, which a key declared under a container is not. It tags each line, since
# a file's leaves print before its declared keys. A file whose path does not
# start with `$dir` is read but not walked (see compare).
# shellcheck disable=SC2016 # the quoted text is a jq program, not shell
readonly SCHEMA_LINES='
def container: . == "properties" or . == "patternProperties" or . == "$defs" or . == "definitions";
def escaped: tojson | .[1:-1];
def step($at; $name): if $at == null then $name else $at + "." + $name end;
def lines($at; $key):
    ($key | container) as $declares
    | if type == "object" then
        . as $node
        | keys_unsorted[]
        | select(. != "examples" or $declares)
        | . as $name
        | step($at; $name | escaped) as $at
        | (if $declares then [1, "\($at)=declared"] else empty end), ($node[$name] | lines($at; $name))
    elif type == "array" then
        step($at; "[]") as $at
        | .[]
        | (if $declares then [1, "\($at)=declared"] else empty end), lines($at; 0)
    elif $key == null or $key == "description" or $key == "title" or $key == "$id" then empty
    else [0, "\($at)=\(tojson)"]
    end;
if input_filename | startswith($dir) then
    "schema\t\(input_filename | escaped)\t" as $file
    | [lines(null; null)]
    | (.[] | select(.[0] == 0) | $file + .[1]), (.[] | select(.[0] == 1) | $file + .[1])
else empty
end
'

# schema_files <tree>: the tree's schema files, relative to it, one per line, sorted.
schema_files() {
  [ -d "$1/$SCHEMA_DIR" ] || return 0
  (cd "$1" && find "$SCHEMA_DIR" -type f -name '*.json' | LC_ALL=C sort)
}

# schemas <tree> <file>...: the SCHEMA_LINES of the files.
#
# xargs hands jq as many files as one command line holds, from inside the tree
# so `input_filename` names each one as the tree does; a jq per file took
# about twice as long on a tree of 144 schemas. jq parses the files it is
# handed as one stream, so whether they parse can depend on their neighbors.
# On a failure every file in the tree is read one by one, so the error names
# the first file jq could not read, and jq's own error is shown when no file
# fails alone.
schemas() {
  local tree="$1" err file
  shift
  [ "$#" -gt 0 ] || return 0
  if ! { err=$(cd "$tree" && printf '%s\0' "$@" | xargs -0 jq -r --arg dir "$SCHEMA_DIR" "$SCHEMA_LINES" 2>&1 >&3); } 3>&1; then
    while IFS= read -r file; do
      jq empty "$tree/$file" || die "cannot read $tree/$file as JSON" "fix the JSON in $tree/$file, or make it readable, then rerun"
    done < <(schema_files "$tree" 2>/dev/null)
    die "jq could not read the schemas under $tree/$SCHEMA_DIR, though each one parses alone: $err" \
      "rerun once; if the same error repeats, check jq --version, since this step needs jq 1.5 or later"
  fi
}

# compare <base-tree> <head-tree>: fill the caller's `base_files` and
# `head_files` with each tree's schema files in sorted order, as `surface`
# hands them to jq. A file whose bytes match in both trees is written as
# `./<path>` (`/.<path>` when absolute): jq reads the same file in the same
# place in the stream, but the path does not start with SCHEMA_DIR, so its
# lines, which would cancel in comm, are never rendered. When every file
# matches, `head_files` stays empty, since the head side's stream is the one
# the base side has already read. A file that cannot be opened counts as
# changed. find's errors are held back, and `base_unlisted` or `head_unlisted`
# marks a tree it could not fully list.
compare() {
  local base_list head_list sorted line
  base_list=$(schema_files "$1" 2>/dev/null) || base_unlisted=1
  head_list=$(schema_files "$2" 2>/dev/null) || head_unlisted=1
  [ -n "$base_list$head_list" ] || return 0
  sorted=$(printf '%s\n\0%s\n' "$base_list" "$head_list" | python3 -B -I -S -c '
import os
import sys

base, head = map(os.fsencode, sys.argv[1:])
base_names, head_names = (
    [name for name in part.split(b"\n") if name] for part in sys.stdin.buffer.read().split(b"\0")
)


def same(name):
    try:
        with open(os.path.join(base, name), "rb") as a, open(os.path.join(head, name), "rb") as b:
            return os.fstat(a.fileno()).st_size == os.fstat(b.fileno()).st_size and a.read() == b.read()
    except OSError:
        return False


matched = {name for name in set(base_names).intersection(head_names) if same(name)}


def listed(name):
    if name not in matched:
        return name
    return (b"/." if name.startswith(b"/") else b"./") + name


out = sys.stdout.buffer
for name in base_names:
    out.write(b"b\t" + listed(name) + b"\n")
if base_names != head_names or len(matched) != len(base_names):
    for name in head_names:
        out.write(b"h\t" + listed(name) + b"\n")
' "$1" "$2") || die "could not compare the schema files under $1 and $2" \
    "fix the python3 error above, check that both trees are readable, then rerun"
  while IFS= read -r line; do
    case "${line:0:1}" in
      b) base_files+=("${line:2}") ;;
      h) head_files+=("${line:2}") ;;
    esac
  done <<<"$sorted"
}

# cli <tree> [first]: one line per command, flag, and enumerated flag value;
# with `first`, the first line alone, which shows the file describes a command.
cli() {
  local tree="$1" completions="$1/completions/$BIN.bash" first="${2:-}" cli
  [ -d "$tree" ] || die "no such directory: $tree" "pass the path of a checked-out tree"
  [ -f "$completions" ] || die "no completions/$BIN.bash under $tree" \
    "set BIN in this script to the binary whose completions/<name>.bash the tree ships"
  [ -r "$completions" ] || die "cannot read $completions" "make it readable, then rerun"

  # clap_complete writes one `case "${cmd}"` arm per command path, labelled
  # with the words joined by `__subcmd__`; each arm lists its words in
  # `opts` and the values of an enumerated flag in a `compgen -W` under that
  # flag's own arm.
  cli=$(awk -v first="$first" '
        /^    case "\$\{cmd\}" in$/ { dispatch = 1; next }
        !dispatch { next }
        /^        [A-Za-z0-9_]+\)$/ {
            cmd = $1; sub(/\)$/, "", cmd); gsub(/__subcmd__/, " ", cmd); flag = ""; next
        }
        /^            opts="/ {
            line = $0; sub(/^ *opts="/, "", line); sub(/"$/, "", line)
            n = split(line, words, " ")
            for (i = 1; i <= n; i++) { printf "cli\t%s\t%s\n", cmd, words[i]; if (first) exit }
            next
        }
        /^                -[^ ]*\)$/ { flag = $1; sub(/\)$/, "", flag); next }
        flag != "" && /compgen -W "/ {
            line = $0; sub(/.*compgen -W "/, "", line); sub(/".*/, "", line)
            n = split(line, values, " ")
            for (i = 1; i <= n; i++) { printf "cli\t%s\t%s=%s\n", cmd, flag, values[i]; if (first) exit }
            flag = ""; next
        }
    ' "$completions")
  [ -n "$cli" ] || die "found no commands in $completions; did the clap_complete output format change?" \
    "regenerate the completions; if they are current, update the parser in cli() in this script"
  printf '%s\n' "$cli"
}

# matrix <tree>: one line per requirement ID and audit ID in the tree's MATRIX.
matrix() {
  [ -f "$1/$MATRIX" ] || return 0
  jq -r '.rows[] | "matrix\trequirement\t\(.id)", (.verifiers[]? | "matrix\taudit\t\(.audit_id)")' \
    "$1/$MATRIX" || die "cannot read $1/$MATRIX as JSON" \
      "regenerate it with anc emit coverage-matrix in that tree, then rerun"
}

# surface <tree>: one line per contract element, unsorted.
surface() {
  local files=() file
  cli "$1"
  while IFS= read -r file; do
    files+=("$file")
  done < <(schema_files "$1")
  schemas "$1" ${files[@]+"${files[@]}"}
  matrix "$1"
}

# changelog_block <head-tree> <body-file>: tab-separated lines describing the
# changelog block: `six` and the allowed headings, `outside` and each heading
# beyond them, deeper ones included, `bullet`, its section, and the first line of
# its text. The block
# and the six are read from the release's own generate-changelog.py, under
# `## Changelog` or, for a workspace member's MANIFEST, the heading the
# generator reads under `--crate`, so this check and the release notes cannot
# disagree about which sections a PR filled.
changelog_block() {
  python3 -B - "$1" "$2" "$MANIFEST" <<'PY'
import importlib.util
import re
import sys
import tomllib
from pathlib import Path

tree, body = Path(sys.argv[1]), Path(sys.argv[2])
spec = importlib.util.spec_from_file_location(
    "generate_changelog", tree / "scripts/generate-changelog.py"
)
generator = importlib.util.module_from_spec(spec)
spec.loader.exec_module(generator)


# The release passes --crate only for a workspace member's manifest (_lib.sh's
# changelog_crate_args), and only --crate reads a declared heading.
manifest = Path(sys.argv[3])
label = "Changelog"
if manifest != Path("Cargo.toml"):
    try:
        crate = tomllib.loads((tree / manifest).read_text(encoding="utf-8"))["package"]["name"]
    except (OSError, KeyError, tomllib.TOMLDecodeError) as error:
        sys.exit(f"{manifest}: cannot read its [package] name: {error}")
    label = generator.read_crate_changelog_config(tree.resolve(), crate)["heading"]
text = body.read_text(encoding="utf-8")
heading = rf"^## {re.escape(label)}\s*$"
sections = generator.extract_changelog_sections(text, heading)
print("six\t" + ", ".join(f"### {name}" for name in generator.CATEGORIES))
for name, bullets in sections.items():
    if name not in generator.CATEGORIES:
        print(f"outside\t### {name}")
    for bullet in bullets:
        first = bullet.removeprefix("- ").splitlines()
        print(f"bullet\t{name}\t{first[0] if first else ''}")
# Two fence states run side by side. The page's: a dedent ends a fence only when
# the fence sits in a list item, since the dedent ends the item and everything
# in it; a fence outside any item runs to its closing marker, as GitHub renders
# it. `item` is the open item's content offset. The generator's, mirrored from
# extract_changelog_sections: it opens only on an indented marker under a
# section that already has a bullet. A `### ` line the two disagree on is
# filed by one and hidden by the other.
fence = None
item = None
blank = True
gen_fence = None
gen_current = None
gen_filled = {}
for line in (generator.slice_below(text, heading) or "").split("\n"):
    gen_in = gen_fence is not None
    if gen_in:
        if line.strip().startswith(gen_fence):
            gen_fence = None
    elif re.match(r"### (.+)", line):
        gen_current = line[4:].strip()
        gen_filled.setdefault(gen_current, False)
    elif gen_current is not None:
        gen_opener = generator.FENCE_OPEN_RE.match(line)
        if gen_opener and gen_filled[gen_current]:
            gen_fence = gen_opener.group(1)
        elif line.startswith("- "):
            gen_filled[gen_current] = True
    lead = len(line) - len(line.lstrip(" "))
    in_fence = False
    if fence is not None:
        marker, offset = fence
        if offset is not None and line.strip() and lead < offset:
            fence = None
            item = None
        else:
            if line.strip().startswith(marker):
                fence = None
            in_fence = True
    h3 = re.match(r"### (.+)", line)
    if h3 and in_fence != gen_in:
        reason = "the page renders it as code" if in_fence else "the generator reads it as fenced text"
        print(f"fenced\t### {h3.group(1).strip()} ({reason})")
    if in_fence:
        continue
    bullet = re.match(r"( {0,3}(?:[-*+]|\d{1,9}[.)]))([ \t]*)(?=\S|$)", line)
    if bullet and (bullet.group(2) or line.strip() == bullet.group(1).strip()):
        gap = len(bullet.group(2).expandtabs())
        item = len(bullet.group(1)) + (gap if 1 <= gap <= 4 else 1)
    elif line.strip() and item is not None and lead < item and (
        blank or re.match(r" {0,3}(?:#{1,6}(?:[ \t]|$)|`{3,}|~{3,})", line)
    ):
        item = None
    blank = not line.strip()
    opener = re.match(r"(\s*)(`{3,}(?!.*`)|~{3,})", line)
    if opener:
        fence = (opener.group(2), item)
    elif re.match(r"[ \t]*#{3,6}[ \t]+\S", line) and not re.match(r"### ", line):
        print("outside\t" + re.sub(r"\s+", " ", line.strip()))
PY
}

# list <lines>: the first LISTED lines, indented, and a count of the rest.
# sed reads the whole here-string: a `| head` stage would stop reading early,
# and under pipefail the writer's SIGPIPE would end the script.
list() {
  local total
  total=$(wc -l <<<"$1")
  sed -n "1,${LISTED}s/^/  /p" <<<"$1"
  [ "$total" -le "$LISTED" ] || echo "  ... and $((total - LISTED)) more"
}

check() {
  local base="$1" head="$2" body="$3" base_surface head_surface added added_cli removed block outside fenced sections rc=0
  local base_files=() head_files=() cli_same="" base_unlisted="" head_unlisted=""
  [ -f "$body" ] || die "no PR body at $body" "pass the path of a file holding the PR description"
  compare "$base" "$head"
  # Matching completions describe the same CLI on both sides, so only the base
  # side reads them, and only to its first command, which the format check needs.
  if cmp -s "$base/completions/$BIN.bash" "$head/completions/$BIN.bash"; then
    cli_same=1
  fi
  base_surface=$({
    if [ -n "$cli_same" ]; then
      cli "$base" first >/dev/null
    else
      cli "$base"
    fi
    # A tree find could not fully list is listed again where its error belongs.
    [ -z "$base_unlisted" ] || schema_files "$base" >/dev/null
    schemas "$base" ${base_files[@]+"${base_files[@]}"}
    matrix "$base"
  } | LC_ALL=C sort -u)
  head_surface=$({
    [ -n "$cli_same" ] || cli "$head"
    [ -z "$head_unlisted" ] || schema_files "$head" >/dev/null
    schemas "$head" ${head_files[@]+"${head_files[@]}"}
    matrix "$head"
  } | LC_ALL=C sort -u)
  added=$(LC_ALL=C comm -13 <(printf '%s\n' "$base_surface") <(printf '%s\n' "$head_surface"))
  removed=$(LC_ALL=C comm -23 <(printf '%s\n' "$base_surface") <(printf '%s\n' "$head_surface"))
  block=$(changelog_block "$head" "$body") \
    || die "could not read the changelog block with $head/scripts/generate-changelog.py" \
      "fix the error above in that script, in $head/$MANIFEST, or in $body, then rerun"
  sections=$(awk -F'\t' '$1 == "bullet" { print $2 }' <<<"$block")

  if [ -z "$added$removed" ]; then
    echo "check-surface-bump: the $BIN surface did not grow or shrink"
  fi

  if [ -n "$removed" ]; then
    if awk -F'\t' '$1 == "bullet" && $2 == "Breaking changes" && index($3, "Remove") == 1 { found = 1 } END { exit !found }' <<<"$block"; then
      echo "check-surface-bump: the $BIN surface lost entries and ### Breaking changes has a bullet starting \"Remove\"; confirm it covers each:"
      list "$removed"
    else
      annotate error "the $BIN surface lost entries, and ### Breaking changes has no bullet starting \"Remove\""
      list "$removed" >&2
      echo "fix: add a ### Breaking changes bullet starting \"Remove\" that names the removal; a rename, a retype, or a widened type (a string that may now be null) counts as a removal here, so open its bullet with \"Remove\" and name what replaces it" >&2
      rc=1
    fi
  fi

  if [ -n "$added" ]; then
    added_cli=$(awk -F'\t' '$1 == "cli" || $1 == "matrix"' <<<"$added")
    if grep -qxE "$MINOR_OR_HIGHER" <<<"$sections"; then
      echo "check-surface-bump: the $BIN surface grew and the changelog block names a minor-or-higher section; confirm it covers each:"
      list "$added"
    elif [ -z "$added_cli" ] && grep -qx Fixed <<<"$sections"; then
      echo "check-surface-bump: only the $BIN schemas grew and ### Fixed has a bullet; confirm each entry describes output the binary already prints and its docs already describe:"
      list "$added"
    elif [ -z "$added_cli" ]; then
      annotate error "the $BIN schemas grew, so the changelog block needs a bullet under ### Added (or ### Deprecated or ### Breaking changes), or under ### Fixed when the schema catches up to output the binary already prints"
      list "$added" >&2
      echo "fix: file a new field or document under ### Added, ### Deprecated, or ### Breaking changes, and a schema catching up to documented output under ### Fixed" >&2
      rc=1
    else
      annotate error "the $BIN surface grew, so the changelog block needs a bullet under ### Added (or ### Deprecated or ### Breaking changes); an addition is a minor"
      list "$added" >&2
      echo "fix: file the addition under ### Added, ### Deprecated, or ### Breaking changes" >&2
      rc=1
    fi
  fi

  outside=$(awk -F'\t' '$1 == "outside" { printf "%s%s", sep, $2; sep = ", " }' <<<"$block")
  if [ -n "$outside" ]; then
    annotate error "the changelog block has a heading outside the six in RELEASES.md: $outside"
    echo "fix: use one of $(awk -F'\t' '$1 == "six" { print $2 }' <<<"$block"); a contract removal is a ### Breaking changes bullet starting \"Remove\"" >&2
    rc=1
  fi
  fenced=$(awk -F'\t' '$1 == "fenced" { printf "%s%s", sep, $2; sep = ", " }' <<<"$block")
  if [ -n "$fenced" ]; then
    annotate error "the PR page and the release read a ### line in the changelog block differently: $fenced"
    echo "fix: close each fence before the next ### heading, and put a ### line meant as code in a fence indented under a bullet, where both read it as code" >&2
    rc=1
  fi
  return "$rc"
}

case "${1:-}" in
  -h | --help)
    awk 'NR > 1 && !/^#/ { exit } NR > 1 { sub(/^# ?/, ""); print }' "$0"
    exit 0
    ;;
esac

command -v jq >/dev/null || die "jq is not installed" "install jq, then rerun"

case "${1:-}" in
  surface)
    [ "$#" -eq 2 ] || die "usage: $0 surface <tree>" "pass one tree; --help describes it"
    surface "$2"
    ;;
  check)
    [ "$#" -eq 4 ] || die "usage: $0 check <base-tree> <head-tree> <pr-body-file>" \
      "pass both trees and the PR body file; --help describes them"
    command -v python3 >/dev/null || die "python3 is not installed" "install python3, then rerun"
    # The comparison changelog_block's Python makes, so `./Cargo.toml` is the root.
    if python3 -B -I -S -c 'import sys; from pathlib import Path; sys.exit(Path(sys.argv[1]) == Path("Cargo.toml"))' "$MANIFEST"; then
      command -v cargo >/dev/null \
        || die "cargo is not installed, and MANIFEST is $MANIFEST, not the root Cargo.toml, so its changelog heading comes from cargo metadata" \
          "install cargo, then rerun"
    fi
    check "$2" "$3" "$4"
    ;;
  *)
    die "usage: $0 surface <tree> | check <base-tree> <head-tree> <pr-body-file>" \
      "name surface or check; --help describes both"
    ;;
esac
