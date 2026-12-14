# shellcheck shell=sh
# A command tree three levels deep, run as the body of a /bin/sh script
# (`test_project_with_sh_script`). Every call appends its arguments to
# argv.log beside the script, so a test can read what was spawned.
#
#   pr       a gh-shaped group: bare USAGE heading, `name:` entries
#   config   repeats the top-level help, so it lists every top-level command
#   run      takes a script: its description names <command>, its usage
#            names <script>, and it lists scripts under Commands:
#   repo     a cobra-shaped group: two usage lines, the second [command];
#            lists built-ins and one command whose help hangs
#   version  a leaf
printf '%s\n' "$*" >>"$(dirname "$0")/argv.log"

top() {
  printf 'Usage: tool [OPTIONS] <COMMAND>\n\nCommands:\n'
  printf '  pr       Work with pull requests\n'
  printf '  config   Show the configuration\n'
  printf '  run      Run a script\n'
  printf '  repo     Work with repositories\n'
  printf '  version  Print the version\n'
  printf '  help     Print help\n'
  printf '\nOptions:\n  -h, --help  Print help\n'
}

case "$*" in
  "--help" | "config --help" | "help --help") top ;;
  "pr --help")
    printf 'Work with pull requests\n\nUSAGE\n  tool pr <command> [flags]\n\n'
    printf 'AVAILABLE COMMANDS\n  list:        List pull requests\n'
    printf '  view:        View a pull request\n  help:        Help about any command\n'
    ;;
  "pr list --help")
    printf 'Usage: tool pr list <command>\n\nCommands:\n  deeper  Three levels down\n'
    ;;
  "run --help")
    printf 'Run a <command> from package.json\n\nUsage: tool run [flags] <script>\n\n'
    printf 'Commands:\n  build    Run the build script\n  test     Run the test script\n'
    ;;
  "repo --help")
    printf 'Work with repositories\n\nUsage:\n  tool repo [flags]\n  tool repo [command]\n\n'
    printf 'Available Commands:\n  clone        Clone a repository\n'
    printf '  complete     Complete a word\n  completion   Print a completion script\n'
    printf '  completions  Print completion scripts\n  slow         Answer slowly\n'
    printf '  view         View a repository\n'
    ;;
  "repo slow --help") sleep 30 ;;
  *--help) printf 'Usage: tool leaf [flags]\n' ;;
  *) echo "ran without --help: $*" ;;
esac
