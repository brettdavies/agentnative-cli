//! Pre-parse argv transformation that inserts `audit` as the implicit default
//! subcommand. Lives separately so `main.rs` stays focused on orchestration
//! and so the injection logic is unit-testable in isolation.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};

use crate::cli::Cli;

/// Inject `audit` as the default subcommand when the first non-flag argument
/// is not a recognized subcommand.
///
/// Bare invocation (no args beyond the program name) is left untouched so
/// clap's `arg_required_else_help` still prints help and exits 2. This is a
/// non-negotiable fork-bomb guard: when agentnative dogfoods itself, a bare
/// spawn must not recurse into `audit .`.
///
/// Flag-value pairing is essential: `anc --command audit` must not be misread
/// as the explicit `audit` subcommand just because `audit` happens to follow a
/// value-taking flag. The scanner consults clap introspection to learn which
/// flags consume the next token.
pub fn inject_default_subcommand<I>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<OsString> = args.into_iter().collect();
    if args.len() <= 1 {
        return args;
    }

    let cmd = <Cli as clap::CommandFactory>::command();

    // Known subcommand names (including aliases). Clap auto-generates a `help`
    // subcommand that is NOT returned by `get_subcommands()`, so add it
    // explicitly — otherwise `anc help` is treated as a path.
    let mut known: Vec<String> = cmd
        .get_subcommands()
        .flat_map(|sc| {
            std::iter::once(sc.get_name().to_string()).chain(sc.get_all_aliases().map(String::from))
        })
        .collect();
    known.push(String::from("help"));

    // Build two flag catalogues from clap introspection:
    //   - top_level_flags: long/short names defined on `Cli` itself
    //     (e.g. `--quiet`, `-q`, plus clap's auto `--help`/`--version`).
    //   - all_value_flags: every value-taking flag across `Cli` and every
    //     subcommand (e.g. `--command`, `--output`, `--principle`).
    // Any flag whose base name is missing from `top_level_flags` is
    // subcommand-scoped — its presence is a strong signal the user wants
    // the implicit `audit` subcommand even if no positional arg follows.
    let top_level_flags: HashSet<String> = cmd
        .get_arguments()
        .filter(|a| !a.is_positional())
        .flat_map(|a| {
            let mut names = Vec::new();
            if let Some(l) = a.get_long() {
                names.push(format!("--{l}"));
            }
            if let Some(s) = a.get_short() {
                names.push(format!("-{s}"));
            }
            names
        })
        // Clap auto-generates these regardless of whether they appear in
        // get_arguments() at every version, so add them defensively.
        .chain(
            ["--help", "-h", "--version", "-V"]
                .into_iter()
                .map(String::from),
        )
        .collect();
    let all_value_flags = value_flags(&cmd);

    // Reduce a flag token to its canonical base form for set membership.
    // `--flag` / `--flag=value` -> `--flag`. `-X` / `-Xvalue` -> `-X`.
    let base_form = |token: &str| -> Option<String> {
        if let Some(rest) = token.strip_prefix("--") {
            let name = rest.split('=').next().unwrap_or(rest);
            return Some(format!("--{name}"));
        }
        if let Some(rest) = token.strip_prefix('-') {
            return rest.chars().next().map(|c| format!("-{c}"));
        }
        None
    };

    let consumes_next = |token: &str| consumes_next(token, &all_value_flags);

    let inject = |args: Vec<OsString>, subcommand: &str| -> Vec<OsString> {
        let mut injected = Vec::with_capacity(args.len() + 1);
        injected.push(args[0].clone());
        injected.push(OsString::from(subcommand));
        injected.extend(args.into_iter().skip(1));
        injected
    };
    let inject_audit = |args: Vec<OsString>| -> Vec<OsString> { inject(args, "audit") };
    // A positional token that reads as a network target routes to `web`
    // instead: a strict grammar (`web_audit::target` states it) that an
    // existing path always wins.
    // Without the `web` feature there is no `web` subcommand, so every
    // token routes to `audit`.
    let inject_for = |args: Vec<OsString>, token: &str| -> Vec<OsString> {
        #[cfg(feature = "web")]
        if crate::web_audit::target::routes_to_web(token) {
            return inject(args, "web");
        }
        #[cfg(not(feature = "web"))]
        let _ = token;
        inject(args, "audit")
    };

    let mut i = 1;
    let mut saw_subcommand_flag = false;
    let mut saw_top_level_terminator = false;
    while i < args.len() {
        let token = args[i].to_string_lossy();

        // POSIX `--` separator: anything after is positional. Inject `audit`
        // before it so clap routes the remaining tokens to the Audit subcommand.
        if token == "--" {
            return if i + 1 >= args.len() {
                args
            } else {
                inject_audit(args)
            };
        }

        if token.starts_with('-') {
            // Track whether this flag belongs to a subcommand rather than the
            // top-level Cli. If so, the user clearly intends `audit` even when
            // no positional argument follows (e.g. `anc --command rg`).
            if let Some(base) = base_form(&token) {
                // `--help` / `-h` / `--version` / `-V` are top-level
                // terminators: clap renders help or version and exits before
                // any subcommand parser runs. If they appear, the user is
                // operating on the top-level Cli, not requesting `audit`
                // injection — even when a value-taking flag like `--output`
                // follows (which the JSON-mode sniff in main re-reads to
                // decide envelope shape).
                if matches!(base.as_str(), "--help" | "-h" | "--version" | "-V") {
                    saw_top_level_terminator = true;
                } else if !top_level_flags.contains(&base) {
                    saw_subcommand_flag = true;
                }
            }
            i += if consumes_next(&token) { 2 } else { 1 };
            continue;
        }

        return if known.iter().any(|k| k == &*token) {
            args
        } else {
            let token = token.into_owned();
            inject_for(args, &token)
        };
    }

    // No non-flag token. Inject `audit` if any subcommand-scoped flag appeared
    // (e.g. `anc --command rg`, `anc --output json`). Otherwise leave the args
    // alone so clap can handle bare `--help` / `--version` / `-q` natively.
    if saw_subcommand_flag && !saw_top_level_terminator {
        return inject_audit(args);
    }

    args
}

/// What the caller may have meant when clap rejected a flag the other verb declares,
/// after a token went to the verb that lacks it. Routing reads the token alone, so
/// `anc foo.corp --no-external-dns` reaches `audit`, and `anc missing.dev --principle 2`
/// reaches `web`. It is a sentence rather than a next step, because a mistyped name
/// must not become a command an agent runs.
#[cfg(feature = "web")]
pub fn misrouted_flag_hint(error: &clap::Error, argv: &[OsString]) -> Option<String> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};

    use crate::web_audit::target::{bare_name_path_form, redact_userinfo, website_hint};

    if error.kind() != ErrorKind::UnknownArgument {
        return None;
    }
    let rejected = match error.get(ContextKind::InvalidArg)? {
        ContextValue::String(arg) => arg.split('=').next()?.to_string(),
        _ => return None,
    };
    let verb = argv.get(1)?.to_str()?;
    let other = match verb {
        "audit" => "web",
        "web" => "audit",
        _ => return None,
    };
    let command = <Cli as clap::CommandFactory>::command();
    let declares = command.find_subcommand(other)?.get_arguments().any(|arg| {
        arg.get_long()
            .is_some_and(|long| rejected == format!("--{long}"))
    });
    if !declares {
        return None;
    }
    let (at, token) = first_positional(&command, &argv[2..])?;
    let (meant, as_meant) = if verb == "audit" {
        website_hint(token)?;
        ("a website", redact_userinfo(token))
    } else if redact_userinfo(token) == token {
        ("a path", bare_name_path_form(token)?)
    } else {
        return None;
    };
    let mut words = vec![OsString::from("anc"), OsString::from(other)];
    for (i, arg) in argv[2..].iter().enumerate() {
        words.push(if i == at {
            OsString::from(&as_meant)
        } else {
            arg.clone()
        });
    }
    Some(format!(
        "if it names {meant}, `{}` audits it",
        format_invocation(&words)
    ))
}

/// The first positional word in `args` and its index, stepping over each flag's value
/// as routing does, so a flag's value is never read as the target.
#[cfg(feature = "web")]
fn first_positional<'a>(cli: &clap::Command, args: &'a [OsString]) -> Option<(usize, &'a str)> {
    let flags = value_flags(cli);
    let mut words = args.iter().map(|arg| arg.to_str()).enumerate();
    while let Some((at, word)) = words.next() {
        let word = word?;
        if word == "--" {
            return words.next().and_then(|(at, word)| Some((at, word?)));
        }
        if !word.starts_with('-') || word == "-" {
            return Some((at, word));
        }
        if consumes_next(word, &flags) {
            words.next();
        }
    }
    None
}

/// No `web` verb to have meant, in a build without the feature.
#[cfg(not(feature = "web"))]
pub fn misrouted_flag_hint(_error: &clap::Error, _argv: &[OsString]) -> Option<String> {
    None
}

/// Every value-taking flag across `Cli` and its subcommands, by long and short name.
type ValueFlags = Vec<(Option<String>, Option<char>)>;

fn value_flags(cmd: &clap::Command) -> ValueFlags {
    std::iter::once(cmd)
        .chain(cmd.get_subcommands())
        .flat_map(clap::Command::get_arguments)
        .filter(|arg| {
            !arg.is_positional()
                && matches!(
                    arg.get_action(),
                    clap::ArgAction::Set | clap::ArgAction::Append
                )
        })
        .map(|arg| (arg.get_long().map(String::from), arg.get_short()))
        .collect()
}

/// Whether `token` is a flag whose value is the next word.
fn consumes_next(token: &str, flags: &ValueFlags) -> bool {
    // `--flag=value` carries the value with it; the next token is independent.
    if token.starts_with("--") && token.contains('=') {
        return false;
    }
    // `-Xvalue` (concatenated short flag) — same.
    if token.starts_with('-') && !token.starts_with("--") && token.len() > 2 {
        return false;
    }
    if let Some(rest) = token.strip_prefix("--") {
        return flags.iter().any(|(l, _)| l.as_deref() == Some(rest));
    }
    if let Some(rest) = token.strip_prefix('-')
        && let Some(c) = rest.chars().next().filter(|_| rest.len() == 1)
    {
        return flags.iter().any(|(_, s)| *s == Some(c));
    }
    false
}

/// The invocation to suggest rerunning: `argv` with `anc` for the program
/// name and every `--bin` dropped, so a suggestion keeps the caller's
/// other flags and adds its own `--bin`.
pub fn rerun_argv(argv: &[OsString]) -> Vec<OsString> {
    let mut out = vec![OsString::from("anc")];
    let mut args = argv.iter().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--bin" {
            args.next();
            continue;
        }
        if arg.to_str().is_some_and(|a| a.starts_with("--bin=")) {
            continue;
        }
        out.push(arg.clone());
    }
    out
}

/// `anc <subcommand path> --help` for the deepest subcommand `argv` names,
/// `argv` being the invocation after [`inject_default_subcommand`].
pub fn help_command(argv: &[OsString]) -> String {
    let mut command = <Cli as clap::CommandFactory>::command();
    let mut path = vec![String::from("anc")];
    for arg in argv.iter().skip(1) {
        let Some(sub) = arg
            .to_str()
            .and_then(|name| command.find_subcommand(name))
            .cloned()
        else {
            continue;
        };
        path.push(sub.get_name().to_string());
        command = sub;
    }
    path.push(String::from("--help"));
    path.join(" ")
}

/// Format a captured argv vector as a shell-quoted command string, suitable
/// for the scorecard's `run.invocation` field. Uses single-quote quoting:
/// args containing whitespace, single quotes, double quotes, or shell
/// metacharacters are wrapped in `'…'`, with embedded `'` escaped as
/// `'\''`. Lossy UTF-8 conversion is intentional — the field records what
/// the user typed for human review, not for byte-perfect replay.
///
/// Captured *before* `inject_default_subcommand` rewrites the args, so the
/// recorded command reflects user intent (`anc .` stays as `anc .`, not
/// `anc audit .`).
pub fn format_invocation(args: &[OsString]) -> String {
    args.iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The invocation a bug report reruns: `anc` for the program name, no quiet flag,
/// which clap refuses beside `--verbose`, and `--verbose` once, ahead of any `--`
/// that would swallow it. What follows a `--` is the caller's positional, whatever
/// it looks like.
pub fn verbose_rerun(args: &[OsString]) -> String {
    let flags = args
        .iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .filter(|arg| *arg != "--quiet" && *arg != "-q");
    let positionals = args.iter().skip(1).skip_while(|arg| *arg != "--");
    let mut out = vec![OsString::from("anc")];
    if !asks_verbose(args) {
        out.push(OsString::from("--verbose"));
    }
    out.extend(flags.chain(positionals).cloned());
    format_invocation(&out)
}

/// Whether the flags, ahead of any `--`, ask for `--verbose`.
pub fn asks_verbose(args: &[OsString]) -> bool {
    flag_given(args, "--verbose", "-v")
}

/// Whether the flags, ahead of any `--`, ask for `--quiet`.
pub fn asks_quiet(args: &[OsString]) -> bool {
    flag_given(args, "--quiet", "-q")
}

fn flag_given(args: &[OsString], long: &str, short: &str) -> bool {
    args.iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == long || arg == short)
}

fn quote_arg(arg: &OsStr) -> String {
    let s = arg.to_string_lossy();
    if s.is_empty() {
        return "''".to_string();
    }
    if needs_quoting(&s) {
        // Single-quote everything; escape embedded single quotes by closing
        // the quoted run, emitting `\'`, and reopening — POSIX-shell idiom.
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for c in s.chars() {
            if c == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(c);
            }
        }
        out.push('\'');
        out
    } else {
        s.into_owned()
    }
}

fn needs_quoting(s: &str) -> bool {
    s.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '\'' | '"'
                    | '\\'
                    | '$'
                    | '`'
                    | '|'
                    | '&'
                    | ';'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '*'
                    | '?'
                    | '['
                    | ']'
                    | '#'
                    | '~'
                    | '!'
            )
    })
}

#[cfg(test)]
mod rerun_tests {
    use super::*;

    fn osv(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn rerun_drops_every_bin_and_names_the_program_anc() {
        let argv = osv(&[
            "/opt/bin/anc",
            "audit",
            ".",
            "--bin",
            "a",
            "--principle",
            "6",
            "--bin=b",
            "--binary",
        ]);
        assert_eq!(
            rerun_argv(&argv),
            osv(&["anc", "audit", ".", "--principle", "6", "--binary"])
        );
    }

    #[test]
    fn help_follows_the_subcommand_path() {
        assert_eq!(
            help_command(&osv(&["anc", "audit", ".", "--output", "json"])),
            "anc audit --help"
        );
        assert_eq!(
            help_command(&osv(&["anc", "skill", "install", "nohost"])),
            "anc skill install --help"
        );
        assert_eq!(help_command(&osv(&["anc", "--json"])), "anc --help");
    }
}

#[cfg(test)]
mod tests {
    use super::{format_invocation, inject_default_subcommand, verbose_rerun};
    use std::ffi::OsString;

    fn args(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    fn names(v: Vec<OsString>) -> Vec<String> {
        v.into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn bare_invocation_is_untouched() {
        // Fork-bomb guard: no injection for bare `anc`.
        let out = inject_default_subcommand(args(&["anc"]));
        assert_eq!(names(out), vec!["anc"]);
    }

    #[test]
    fn dot_path_gets_audit_injected() {
        let out = inject_default_subcommand(args(&["anc", "."]));
        assert_eq!(names(out), vec!["anc", "audit", "."]);
    }

    #[test]
    fn global_short_flag_before_path_gets_audit_injected_in_canonical_position() {
        // `audit` goes before the global flag so clap parses
        // ["anc", "audit", "-q", "."] cleanly.
        let out = inject_default_subcommand(args(&["anc", "-q", "."]));
        assert_eq!(names(out), vec!["anc", "audit", "-q", "."]);
    }

    #[test]
    fn global_long_flag_before_path_gets_audit_injected() {
        let out = inject_default_subcommand(args(&["anc", "--quiet", "."]));
        assert_eq!(names(out), vec!["anc", "audit", "--quiet", "."]);
    }

    #[test]
    fn explicit_audit_subcommand_is_untouched() {
        let out = inject_default_subcommand(args(&["anc", "audit", "."]));
        assert_eq!(names(out), vec!["anc", "audit", "."]);
    }

    #[test]
    fn explicit_completions_subcommand_is_untouched() {
        let out = inject_default_subcommand(args(&["anc", "completions", "bash"]));
        assert_eq!(names(out), vec!["anc", "completions", "bash"]);
    }

    #[test]
    fn help_flag_alone_is_untouched() {
        // `anc --help` — no non-flag token, no injection.
        let out = inject_default_subcommand(args(&["anc", "--help"]));
        assert_eq!(names(out), vec!["anc", "--help"]);
    }

    #[test]
    fn version_flag_alone_is_untouched() {
        let out = inject_default_subcommand(args(&["anc", "--version"]));
        assert_eq!(names(out), vec!["anc", "--version"]);
    }

    #[test]
    fn quiet_flag_alone_is_untouched() {
        // `anc -q` with no path — `-q` is a top-level Cli flag, not a
        // subcommand flag, so we leave args alone and let the `None` arm
        // in `run()` print help and exit 2.
        let out = inject_default_subcommand(args(&["anc", "-q"]));
        assert_eq!(names(out), vec!["anc", "-q"]);
    }

    #[test]
    fn help_subcommand_passes_through() {
        // `anc help` — clap auto-generates the `help` subcommand. It is NOT
        // returned by `get_subcommands()` so we add it explicitly. Without
        // that, `help` would be misclassified as a path.
        let out = inject_default_subcommand(args(&["anc", "help"]));
        assert_eq!(names(out), vec!["anc", "help"]);
    }

    #[test]
    fn help_subcommand_with_target_passes_through() {
        let out = inject_default_subcommand(args(&["anc", "help", "audit"]));
        assert_eq!(names(out), vec!["anc", "help", "audit"]);
    }

    #[test]
    fn command_flag_value_matching_subcommand_name_is_paired() {
        // `anc --command audit` — `audit` is the value of `--command`, NOT the
        // explicit subcommand. The scanner pairs the value-taking flag with
        // its argument and proceeds to inject `audit` (because `--command` is
        // a subcommand-scoped flag with no positional following).
        let out = inject_default_subcommand(args(&["anc", "--command", "audit"]));
        assert_eq!(names(out), vec!["anc", "audit", "--command", "audit"]);
    }

    #[test]
    fn command_flag_with_no_positional_injects_audit() {
        // `anc --command rg` — subcommand-scoped flag with no positional.
        // Without injection, clap would reject `--command` at the top level.
        let out = inject_default_subcommand(args(&["anc", "--command", "rg"]));
        assert_eq!(names(out), vec!["anc", "audit", "--command", "rg"]);
    }

    #[test]
    fn output_flag_with_no_positional_injects_audit() {
        // `anc --output json --source` — only flags, but `--output` and
        // `--source` are both subcommand-scoped, so inject `audit`.
        let out = inject_default_subcommand(args(&["anc", "--output", "json", "--source"]));
        assert_eq!(
            names(out),
            vec!["anc", "audit", "--output", "json", "--source"]
        );
    }

    #[test]
    fn equals_form_value_flag_is_recognized_as_subcommand_scoped() {
        // `anc --output=json --source` — equals form. The scanner classifies
        // `--output=json` as a single subcommand-scoped token (no separate
        // value to skip) and still injects `audit`.
        let out = inject_default_subcommand(args(&["anc", "--output=json", "--source"]));
        assert_eq!(
            names(out),
            vec!["anc", "audit", "--output=json", "--source"]
        );
    }

    #[test]
    fn principle_value_flag_pairs_with_numeric_value() {
        // `anc --principle 4` — `4` is the value, not a path candidate.
        let out = inject_default_subcommand(args(&["anc", "--principle", "4"]));
        assert_eq!(names(out), vec!["anc", "audit", "--principle", "4"]);
    }

    #[test]
    fn double_dash_separator_injects_audit_before_separator() {
        // `anc -- .` — POSIX `--` ends option parsing. Inject before it so
        // clap's `audit` parser sees `-- .`.
        let out = inject_default_subcommand(args(&["anc", "--", "."]));
        assert_eq!(names(out), vec!["anc", "audit", "--", "."]);
    }

    #[test]
    fn double_dash_alone_passes_through() {
        // `anc --` with nothing after — let clap handle it natively.
        let out = inject_default_subcommand(args(&["anc", "--"]));
        assert_eq!(names(out), vec!["anc", "--"]);
    }

    #[test]
    fn directory_path_gets_audit_injected() {
        let out = inject_default_subcommand(args(&["anc", "/some/dir"]));
        assert_eq!(names(out), vec!["anc", "audit", "/some/dir"]);
    }

    #[test]
    fn trailing_flags_pass_through() {
        let out = inject_default_subcommand(args(&["anc", ".", "--output", "json"]));
        assert_eq!(names(out), vec!["anc", "audit", ".", "--output", "json"]);
    }

    // ---- format_invocation ----

    #[test]
    fn verbose_rerun_asks_for_verbose_once() {
        assert_eq!(
            verbose_rerun(&args(&["anc", "web", "my site.dev"])),
            "anc --verbose web 'my site.dev'"
        );
        assert_eq!(
            verbose_rerun(&args(&["anc", "web", "x", "--verbose"])),
            "anc web x --verbose"
        );
        assert_eq!(verbose_rerun(&args(&["anc", "-v", "."])), "anc -v .");
    }

    #[test]
    fn verbose_rerun_drops_what_would_stop_it_running_or_leak_the_path() {
        assert_eq!(
            verbose_rerun(&args(&["anc", "web", "x", "-q"])),
            "anc --verbose web x"
        );
        assert_eq!(
            verbose_rerun(&args(&["anc", "--quiet", "audit", "."])),
            "anc --verbose audit ."
        );
        assert_eq!(
            verbose_rerun(&args(&["/home/someone/.cargo/bin/anc", "audit", "."])),
            "anc --verbose audit ."
        );
        assert_eq!(
            verbose_rerun(&args(&["anc", "audit", "--", "."])),
            "anc --verbose audit -- ."
        );
        assert_eq!(
            verbose_rerun(&args(&["anc", "audit", "--", "-q"])),
            "anc --verbose audit -- -q"
        );
        assert_eq!(
            verbose_rerun(&args(&["anc", "audit", "--", "-v"])),
            "anc --verbose audit -- -v"
        );
    }

    #[test]
    fn format_invocation_simple_args_unquoted() {
        let out = format_invocation(&args(&["anc", "audit", "."]));
        assert_eq!(out, "anc audit .");
    }

    #[test]
    fn format_invocation_pre_injection_user_intent_preserved() {
        // Plan R4 intent check: a user who typed `anc .` MUST see `anc .` in
        // the scorecard, not `anc audit .` (which would be a fact about anc's
        // internals, not the user's command).
        let out = format_invocation(&args(&["anc", "."]));
        assert_eq!(out, "anc .");
    }

    #[test]
    fn format_invocation_arg_with_space_is_single_quoted() {
        let out = format_invocation(&args(&["anc", "audit", "/tmp/with space/repo"]));
        assert_eq!(out, "anc audit '/tmp/with space/repo'");
    }

    #[test]
    fn format_invocation_arg_with_single_quote_is_escaped() {
        // POSIX-shell escape: close, emit `\'`, reopen.
        let out = format_invocation(&args(&["anc", "audit", "ab'cd"]));
        assert_eq!(out, "anc audit 'ab'\\''cd'");
    }

    #[test]
    fn format_invocation_arg_with_metacharacters_is_quoted() {
        let out = format_invocation(&args(&["anc", "audit", "$(rm -rf)"]));
        assert_eq!(out, "anc audit '$(rm -rf)'");
    }

    #[test]
    fn format_invocation_empty_arg_renders_as_empty_quotes() {
        let out = format_invocation(&args(&["anc", ""]));
        assert_eq!(out, "anc ''");
    }

    #[test]
    fn format_invocation_double_quote_is_quoted() {
        let out = format_invocation(&args(&["anc", "say\"hi"]));
        assert_eq!(out, "anc 'say\"hi'");
    }

    #[test]
    fn format_invocation_round_trip_no_panic_on_invalid_utf8() {
        // Linux-only: build an OsString containing invalid UTF-8. Lossy
        // conversion must not panic; the field carries the lossy form.
        #[cfg(target_os = "linux")]
        {
            use std::ffi::OsString;
            use std::os::unix::ffi::OsStringExt;

            let invalid = OsString::from_vec(vec![0xff, 0xfe]);
            let out = format_invocation(&[OsString::from("anc"), invalid]);
            assert!(out.starts_with("anc "));
        }
    }
}
