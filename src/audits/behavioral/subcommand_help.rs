//! Shared subcommand-help recursion for the behavioral audits that read a
//! subcommand's own `--help`.
//!
//! The example audits probe `<bin> <subcmd> --help` for every top-level
//! subcommand; the gated audits (`p7-limit`, `p7-cursor-pagination`,
//! `p7-timeout-behavioral`, `p6-stdin-input`) probe only the subcommands
//! that trigger their gate, because a CLI puts `--limit` or `--timeout` on
//! the subcommand that needs it. Every probe goes through the runner cache,
//! so audits that read the same subcommand share one spawn, and the skip
//! rules (built-in `help`/`completions`) live in one place.
//!
//! [`HelpTree`] reads one level further, for the audits that grade a
//! capability wherever the help offers it: each command group's own
//! commands, inside a probe count rather than a time limit.

use crate::audits::behavioral::flag_meaning::{self, Meaning};
use crate::runner::help_probe::Flag;
use crate::runner::{BinaryRunner, HelpOutput, RunStatus};

use std::collections::VecDeque;

/// Subcommand names skipped during recursion. `help` echoes top-level help;
/// `completions` and `complete` shells produce huge token-dumps unrelated
/// to the documented surface.
const SKIP_SUBCOMMANDS: &[&str] = &["help", "completions", "completion", "complete"];

/// Probe `<bin> <subcmd> --help` for every top-level subcommand surfaced by
/// the parsed top-level help. Returns `(name, help_output)` for each
/// subcommand whose probe succeeded; subcommands that refuse `--help` or
/// crash are silently dropped so callers can iterate without re-handling
/// probe failures.
///
/// The returned vector preserves the parser's order, which mirrors the
/// `Commands:` section in the binary's help text.
pub(crate) fn probe_subcommands(
    runner: &BinaryRunner,
    top_help: &HelpOutput,
) -> Vec<(String, HelpOutput)> {
    let names: Vec<&str> = top_help.subcommands().iter().map(String::as_str).collect();
    probe_named(runner, &names)
}

/// Probe `<bin> <name> --help` through [`probe_help`] for each of `names`
/// that [`should_skip`] leaves in, keeping the names whose probe returned
/// help.
pub(crate) fn probe_named(runner: &BinaryRunner, names: &[&str]) -> Vec<(String, HelpOutput)> {
    names
        .iter()
        .filter(|name| !should_skip(name))
        .filter_map(|&name| Some((name.to_string(), probe_help(runner, &[name])?)))
        .collect()
}

/// Probe `<bin> <path...> --help`. `None` when the child could not be
/// spawned or printed nothing.
pub(crate) fn probe_help(runner: &BinaryRunner, path: &[&str]) -> Option<HelpOutput> {
    let args: Vec<&str> = path.iter().copied().chain(["--help"]).collect();
    let result = runner.run(&args, &[]);
    // Capture partial output from timeouts/crashes the same way HelpOutput::probe does.
    // Only NotFound / PermissionDenied / Error are dropped here — those mean we
    // couldn't even spawn the child, not that the subcommand misbehaved.
    match result.status {
        RunStatus::Ok | RunStatus::Timeout | RunStatus::Crash { .. } => {
            let mut raw = String::with_capacity(result.stdout.len() + result.stderr.len());
            raw.push_str(&result.stdout);
            raw.push_str(&result.stderr);
            (!raw.trim().is_empty()).then(|| HelpOutput::from_raw(raw))
        }
        _ => None,
    }
}

/// Whether `name` is a built-in the subcommand probes leave alone.
pub(crate) fn should_skip(name: &str) -> bool {
    SKIP_SUBCOMMANDS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

/// The most helps a [`HelpTree`] reads two levels below the top-level help.
/// A count rather than a time limit, so two runs of one binary read the same
/// helps. gh 2.106.1, the largest tree measured, lists 162 commands there.
pub(crate) const BELOW_GROUPS_LIMIT: usize = 256;

/// One help a [`HelpTree`] read: the command path below the tool, and what
/// `<path> --help` printed.
pub(crate) struct TreeHelp {
    pub path: Vec<String>,
    pub help: HelpOutput,
}

/// How much of the tree a walk has read so far.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Reach {
    /// Top-level subcommands whose help was read.
    pub subcommands: usize,
    /// Commands below a command group whose help was read.
    pub below: usize,
    /// Commands the expanded groups list, read or not.
    pub below_listed: usize,
    /// Whether [`BELOW_GROUPS_LIMIT`] stopped the walk with commands left.
    pub cut: bool,
    /// Helps whose run did not end on its own: a timeout, a signal, or a
    /// spawn failure. Their output is neither read nor expanded, because a
    /// partial help depends on the machine.
    pub unanswered: usize,
}

impl Reach {
    /// Where an option definition was looked for, after "no option
    /// definition in": `--help, or in the --help of the 2 subcommands read`.
    pub fn where_read(&self) -> String {
        let subcommands = format!(
            "the --help of the {} subcommand{} read",
            self.subcommands,
            plural(self.subcommands)
        );
        if self.below == 0 {
            return format!("--help, or in {subcommands}");
        }
        let them = if self.subcommands == 1 { "it" } else { "them" };
        let below = if self.cut {
            format!(
                "the --help of the first {BELOW_GROUPS_LIMIT} of the {} commands below {them} \
                 (anc reads at most {BELOW_GROUPS_LIMIT})",
                self.below_listed
            )
        } else {
            format!(
                "the --help of the {} command{} below {them}",
                self.below,
                plural(self.below)
            )
        };
        format!("--help, in {subcommands}, or in {below}")
    }

    /// `; 2 helps did not answer within 5 s and were not read`, or nothing
    /// when every help answered.
    pub fn unanswered_note(&self) -> String {
        match self.unanswered {
            0 => String::new(),
            1 => "; 1 help did not answer within 5 s and was not read".into(),
            n => format!("; {n} helps did not answer within 5 s and were not read"),
        }
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// A breadth-first walk of a tool's help, two levels below the top-level
/// help: every top-level subcommand in help order, then each command a
/// command group lists, group by group. Every probe is `<a> [<b>] --help`
/// through the runner cache, one at a time, so a second walk of the same
/// tree spawns nothing. The walk is lazy: an audit stops pulling helps at
/// its answer, and [`HelpTree::reach`] covers what it read.
///
/// A help counts only when its run ended on its own. A top-level subcommand
/// is a command group, and its listed commands are read, when its help
/// differs from the top-level help (`claude config --help` repeats it) and
/// its usage block names a command placeholder, so a runner that takes a
/// script (`bun run [flags] <file or script>`) never receives one as a
/// command. [`should_skip`] applies at both levels, and at most
/// [`BELOW_GROUPS_LIMIT`] helps are read below the groups.
pub(crate) struct HelpTree<'a> {
    runner: &'a BinaryRunner,
    top: &'a HelpOutput,
    subcommands: VecDeque<String>,
    groups: VecDeque<(String, VecDeque<String>)>,
    below_probed: usize,
    reach: Reach,
}

impl<'a> HelpTree<'a> {
    pub fn new(runner: &'a BinaryRunner, top: &'a HelpOutput) -> Self {
        Self {
            runner,
            top,
            subcommands: unskipped(top),
            groups: VecDeque::new(),
            below_probed: 0,
            reach: Reach::default(),
        }
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    /// `<path> --help` when it ran to its end, counting it as unanswered
    /// otherwise.
    fn answer(&mut self, path: &[&str]) -> Option<HelpOutput> {
        let args: Vec<&str> = path.iter().copied().chain(["--help"]).collect();
        let result = self.runner.run(&args, &[]);
        if result.status != RunStatus::Ok {
            self.reach.unanswered += 1;
            return None;
        }
        Some(HelpOutput::from_raw(format!(
            "{}{}",
            result.stdout, result.stderr
        )))
    }

    /// The commands `help` lists when it is a command group.
    fn children(&self, help: &HelpOutput) -> Option<VecDeque<String>> {
        let group = help.raw() != self.top.raw() && help.usage_names_command();
        group
            .then(|| unskipped(help))
            .filter(|names| !names.is_empty())
    }
}

impl Iterator for HelpTree<'_> {
    type Item = TreeHelp;

    fn next(&mut self) -> Option<TreeHelp> {
        while let Some(name) = self.subcommands.pop_front() {
            let Some(help) = self.answer(&[&name]) else {
                continue;
            };
            self.reach.subcommands += 1;
            if let Some(children) = self.children(&help) {
                self.reach.below_listed += children.len();
                self.groups.push_back((name.clone(), children));
            }
            return Some(TreeHelp {
                path: vec![name],
                help,
            });
        }
        while let Some((group, children)) = self.groups.front_mut() {
            if children.is_empty() {
                self.groups.pop_front();
                continue;
            }
            if self.below_probed == BELOW_GROUPS_LIMIT {
                self.reach.cut = true;
                return None;
            }
            self.below_probed += 1;
            let path = [group.clone(), children.pop_front()?];
            let Some(help) = self.answer(&[&path[0], &path[1]]) else {
                continue;
            };
            self.reach.below += 1;
            return Some(TreeHelp {
                path: path.into(),
                help,
            });
        }
        None
    }
}

/// The subcommands `help` lists that [`should_skip`] leaves in, in help
/// order.
fn unskipped(help: &HelpOutput) -> VecDeque<String> {
    help.subcommands()
        .iter()
        .filter(|name| !should_skip(name))
        .cloned()
        .collect()
}

/// Which of a gate's triggering subcommands advertise what an audit looks
/// for, and where each one advertises it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Coverage<'a> {
    /// Subcommands that advertise it, each with what was found: the matched
    /// flag or phrase, suffixed `, top-level` when only the top-level help
    /// carries it.
    pub with: Vec<(&'a str, String)>,
    /// Subcommands whose own help and the top-level help both lack it,
    /// including any whose `--help` probe returned nothing.
    pub without: Vec<&'a str>,
}

impl Coverage<'_> {
    /// `list (--max), search (--limit, top-level)`.
    pub fn with_list(&self) -> String {
        self.with
            .iter()
            .map(|(name, found)| format!("{name} ({found})"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// `get, show`.
    pub fn without_list(&self) -> String {
        self.without.join(", ")
    }
}

/// Look for what `find` reports in each triggering subcommand's own help,
/// then in the top-level help. A top-level match counts for every
/// subcommand: a flag the top-level help lists (a global `--timeout`) is
/// accepted wherever the subcommand runs.
pub(crate) fn coverage<'a>(
    triggers: &[&'a str],
    top_help: &HelpOutput,
    subhelp: &[(String, HelpOutput)],
    find: impl Fn(&HelpOutput) -> Option<String>,
) -> Coverage<'a> {
    let top_level = find(top_help).map(|found| format!("{found}, top-level"));
    let mut with = Vec::new();
    let mut without = Vec::new();
    for &name in triggers {
        let own = subhelp
            .iter()
            .find(|(sub, _)| sub == name)
            .and_then(|(_, help)| find(help));
        match own.or_else(|| top_level.clone()) {
            Some(found) => with.push((name, found)),
            None => without.push(name),
        }
    }
    Coverage { with, without }
}

/// For each of `names` whose own help declares one of `wanted` that does
/// not count, why, led by the subcommand's name: a single-dash word kept
/// apart from its double-dash spelling ([`HelpOutput::dash_rule_note`]),
/// and with `meaning`, a single letter whose definition does not give it
/// ([`flag_meaning::rejected_note`]). `meaning` is `None` only for `wanted`
/// with no single letter. Empty when no help does; otherwise it starts with
/// a space, ready to close a deny message.
pub(crate) fn dash_rule_notes(
    names: &[&str],
    subhelp: &[(String, HelpOutput)],
    wanted: &[&str],
    meaning: Option<&Meaning>,
) -> String {
    names
        .iter()
        .filter_map(|name| {
            let (_, help) = subhelp.iter().find(|(sub, _)| sub == name)?;
            let note = match meaning {
                Some(meaning) => flag_meaning::notes(help, wanted, meaning),
                None => help.dash_rule_note(wanted),
            }?;
            Some(format!(" In `{name}`, {note}"))
        })
        .collect()
}

/// The first flag in `help` that `wanted` accepts, named by its long form
/// when it has one (`--max`, else `-n`).
pub(crate) fn first_flag(help: &HelpOutput, wanted: impl Fn(&Flag) -> bool) -> Option<String> {
    help.flags()
        .iter()
        .find(|f| wanted(f))
        .map(|f| f.name().to_string())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;
    use crate::audits::behavioral::tests::test_project_with_sh_script;
    use crate::project::Project;

    const TREE: &str = include_str!("../../../tests/fixtures/help-tree/tool.sh");

    /// A runner over `script` whose probes time out after a second, so a
    /// hanging help costs the test one second, and the project that holds
    /// the script and its argv.log.
    fn tree_runner(script: &str) -> (Project, BinaryRunner) {
        let project = test_project_with_sh_script(script);
        let runner = BinaryRunner::new(project.binary_paths[0].clone(), Duration::from_secs(1))
            .expect("create runner");
        (project, runner)
    }

    fn top_help(runner: &BinaryRunner) -> HelpOutput {
        let top = runner.run(&["--help"], &[]);
        HelpOutput::from_raw(format!("{}{}", top.stdout, top.stderr))
    }

    /// Every path the walk yields, joined by a space, and how far it read.
    fn walk(runner: &BinaryRunner) -> (Vec<String>, Reach) {
        let top = top_help(runner);
        let mut tree = HelpTree::new(runner, &top);
        let paths = tree.by_ref().map(|read| read.path.join(" ")).collect();
        (paths, tree.reach().clone())
    }

    /// Each call the script received, as its arguments joined by a space.
    fn spawned(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("argv.log"))
            .expect("argv.log")
            .lines()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn the_walk_reads_every_subcommand_then_each_groups_commands_and_no_deeper() {
        let (project, runner) = tree_runner(TREE);
        let (paths, reach) = walk(&runner);
        assert_eq!(
            paths,
            [
                "pr",
                "config",
                "run",
                "repo",
                "version",
                "pr list",
                "pr view",
                "repo clone",
                "repo view",
            ]
        );
        assert_eq!(
            reach,
            Reach {
                subcommands: 5,
                below: 4,
                below_listed: 5,
                cut: false,
                unanswered: 1,
            }
        );
        let calls = spawned(&project.path);
        assert!(
            calls.iter().all(|call| call.ends_with("--help")),
            "{calls:#?}"
        );
        for never in [
            "pr list deeper --help",
            "config pr --help",
            "run build --help",
            "run test --help",
            "pr help --help",
            "repo complete --help",
            "repo completion --help",
            "repo completions --help",
            "help --help",
        ] {
            assert!(!calls.iter().any(|call| call == never), "spawned `{never}`");
        }
    }

    #[test]
    fn a_help_that_hangs_is_not_read_and_counts_as_unanswered() {
        let (project, runner) = tree_runner(TREE);
        let (paths, reach) = walk(&runner);
        assert!(!paths.iter().any(|path| path == "repo slow"), "{paths:?}");
        assert!(
            spawned(&project.path).contains(&"repo slow --help".to_string()),
            "the slow help was never probed"
        );
        assert_eq!(reach.unanswered, 1);
        assert_eq!(
            reach.unanswered_note(),
            "; 1 help did not answer within 5 s and was not read"
        );
    }

    #[test]
    fn two_walks_of_one_tree_read_the_same_helps_in_the_same_order() {
        let (_, first) = tree_runner(TREE);
        let (_, second) = tree_runner(TREE);
        assert_eq!(walk(&first), walk(&second));
    }

    #[test]
    fn the_walk_stops_at_its_limit_below_the_groups_and_says_so() {
        let script = r#"
case "$*" in
  "--help") printf 'Usage: tool <COMMAND>\n\nCommands:\n  big    Many commands\n' ;;
  "big --help")
    printf 'Usage: tool big <COMMAND>\n\nCommands:\n'
    i=1
    while [ "$i" -le 300 ]; do printf '  c%03d    A command\n' "$i"; i=$((i + 1)); done
    ;;
  *) printf 'Usage: tool leaf\n' ;;
esac
"#;
        let (_, runner) = tree_runner(script);
        let (paths, reach) = walk(&runner);
        assert_eq!(paths.len(), 1 + BELOW_GROUPS_LIMIT);
        assert_eq!(paths.last().map(String::as_str), Some("big c256"));
        assert_eq!(
            reach,
            Reach {
                subcommands: 1,
                below: 256,
                below_listed: 300,
                cut: true,
                unanswered: 0,
            }
        );
        assert_eq!(
            reach.where_read(),
            "--help, in the --help of the 1 subcommand read, or in the --help of the first 256 \
             of the 300 commands below it (anc reads at most 256)"
        );
    }

    #[test]
    fn where_read_names_each_level_the_walk_reached() {
        let one_level = Reach {
            subcommands: 2,
            ..Reach::default()
        };
        assert_eq!(
            one_level.where_read(),
            "--help, or in the --help of the 2 subcommands read"
        );
        let two_levels = Reach {
            subcommands: 35,
            below: 185,
            below_listed: 185,
            ..Reach::default()
        };
        assert_eq!(
            two_levels.where_read(),
            "--help, in the --help of the 35 subcommands read, or in the --help of the 185 \
             commands below them"
        );
        let one_group = Reach {
            subcommands: 1,
            below: 3,
            below_listed: 3,
            ..Reach::default()
        };
        assert_eq!(
            one_group.where_read(),
            "--help, in the --help of the 1 subcommand read, or in the --help of the 3 commands \
             below it"
        );
        let none_below_answered = Reach {
            subcommands: 35,
            below_listed: 10,
            unanswered: 10,
            ..Reach::default()
        };
        assert_eq!(
            none_below_answered.where_read(),
            "--help, or in the --help of the 35 subcommands read"
        );
        assert_eq!(
            Reach {
                unanswered: 2,
                ..Reach::default()
            }
            .unanswered_note(),
            "; 2 helps did not answer within 5 s and were not read"
        );
        assert_eq!(Reach::default().unanswered_note(), "");
    }

    /// A top-level help, and the subcommands P2's own loop probed before the
    /// tree replaced it: every name the parser reads, minus [`should_skip`].
    const DEPTH_ONE: &[(&str, &str, &[&str])] = &[
        (
            "clap's Commands block, with help",
            "Usage: mycli [COMMAND]\n\nCommands:\n  audit   Run audits\n  list    List items\n  help    Print help\n\nOptions:\n  -h, --help  Print help\n",
            &["audit", "list"],
        ),
        (
            "no command block",
            "Usage: mycli [OPTIONS]\n\nOptions:\n  -h, --help  Print help\n",
            &[],
        ),
        (
            "a hand-written block whose entries lead with the tool's name",
            "Usage: tool [options]\n\nCommon commands:\n  tool          Launch\n  tool run      Execute\n  tool build    Compile\n  tool completion zsh  Shell completions\n",
            &["run", "build"],
        ),
    ];

    /// The tree reads the same depth-1 helps P2's loop did, from every
    /// captured top-level help and the table above, when no subcommand is a
    /// group.
    #[test]
    fn the_first_level_is_every_parsed_subcommand_the_skip_list_leaves_in() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/help");
        let mut tops: Vec<(String, String, Option<Vec<String>>)> = DEPTH_ONE
            .iter()
            .map(|(what, help, names)| {
                let names = names.iter().map(|name| (*name).to_string()).collect();
                ((*what).to_string(), (*help).to_string(), Some(names))
            })
            .collect();
        for entry in std::fs::read_dir(&fixtures).expect("help fixtures") {
            let path = entry.expect("fixture entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.ends_with("__--help.txt") {
                let raw =
                    String::from_utf8_lossy(&std::fs::read(&path).expect("fixture")).into_owned();
                tops.push((name.to_string(), raw, None));
            }
        }
        let (project, runner) = tree_runner(
            r#"printf '%s\n' "$*" >>"$(dirname "$0")/argv.log"
printf 'Usage: tool leaf\n'"#,
        );
        let mut misread = Vec::new();
        for (what, raw, expected) in tops {
            let stem = what.split("__").next().unwrap_or_default();
            let top = HelpOutput::from_raw_for_binary(raw, stem);
            let loop_read: Vec<String> = top
                .subcommands()
                .iter()
                .filter(|name| !should_skip(name))
                .cloned()
                .collect();
            if let Some(expected) = expected
                && expected != loop_read
            {
                misread.push(format!(
                    "{what}: the loop read {loop_read:?}, not {expected:?}"
                ));
            }
            let read: Vec<String> = HelpTree::new(&runner, &top)
                .map(|read| read.path.join(" "))
                .collect();
            if read != loop_read {
                misread.push(format!(
                    "{what}: the tree read {read:?}, the loop {loop_read:?}"
                ));
            }
        }
        assert!(misread.is_empty(), "{misread:#?}");
        assert!(
            spawned(&project.path)
                .iter()
                .all(|call| call.split_whitespace().count() == 2 && call.ends_with(" --help")),
            "a probe went below the first level or did not end in --help"
        );
    }

    #[test]
    fn skips_help_and_completions() {
        assert!(should_skip("help"));
        assert!(should_skip("HELP"));
        assert!(should_skip("completions"));
        assert!(should_skip("completion"));
        assert!(should_skip("complete"));
    }

    #[test]
    fn does_not_skip_real_subcommands() {
        assert!(!should_skip("audit"));
        assert!(!should_skip("generate"));
        assert!(!should_skip("schema"));
    }
}
