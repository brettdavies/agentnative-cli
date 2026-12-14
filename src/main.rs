use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(feature = "web")]
use std::sync::Arc;
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use agentnative::argv::{format_invocation, inject_default_subcommand, verbose_rerun};
use agentnative::audit::Audit;
use agentnative::audits::behavioral::{all_behavioral_audits, declared_short_aliases};
use agentnative::audits::project::all_project_audits;
use agentnative::audits::source::all_source_audits;
use agentnative::build_info::ANC_VERSION;
use agentnative::cli::{Cli, Commands, EmitKind, OutputFormat, SkillCmd};
#[cfg(feature = "web")]
use agentnative::cli::{ColorChoice, SiteType};
use agentnative::completions;
use agentnative::error::AppError;
use agentnative::exit_codes::EXIT_COULD_NOT_CHECK;
use agentnative::panics::describe;
use agentnative::principles::matrix;
#[cfg(feature = "web")]
use agentnative::principles::registry::SPEC_VERSION;
use agentnative::principles::registry::{
    ExceptionCategory, SUPPRESSION_EVIDENCE_PREFIX, suppresses,
};
use agentnative::project::select::{self, Choice, Unselected};
use agentnative::project::{DiscoverError, Project};
use agentnative::runner::{BinaryRunner, RunStatus, adopt_orphans};
use agentnative::scorecard::{
    AncInfo, PlatformInfo, RunInfo, RunMetadata, TargetInfo, TextOptions, ToolInfo, audience,
    build_row_results, compute_badge, exit_code, format_json, format_text,
};
use agentnative::spawn_env::withhold_anc_secrets;
#[cfg(feature = "web")]
use agentnative::spawn_env::{WEB_TOKEN_ENV, WEB_TOKEN_HOST_ENV};
use agentnative::types::{AuditGroup, AuditResult, AuditStatus, Confidence};
#[cfg(feature = "web")]
use agentnative::web_audit::credential::{TokenSource, read_token};
#[cfg(feature = "web")]
use agentnative::web_audit::emit as web_emit;
#[cfg(feature = "web")]
use agentnative::web_audit::engine::{FetchHandle, RunInput, RunOutcome, run_web_audit};
#[cfg(feature = "web")]
use agentnative::web_audit::fetch::{proxy, trust};
#[cfg(feature = "web")]
use agentnative::web_audit::handlers::default_handlers;
#[cfg(feature = "web")]
use agentnative::web_audit::registry::{AUDIT_USER_AGENT, check_by_id};
#[cfg(feature = "web")]
use agentnative::web_audit::scorecard::to_wire_json;
#[cfg(feature = "web")]
use agentnative::web_audit::signal::PendingCheck;
#[cfg(feature = "web")]
use agentnative::web_audit::target as web_target;
#[cfg(feature = "web")]
use agentnative::web_audit::token_host::{TokenBinding, read_token_binding};
#[cfg(feature = "web")]
use agentnative::web_audit::{render, transport::UreqTransport};
use agentnative::{anc_toml, argv, audits, color, json_error, output, skill_install};

const SCORECARD_SCHEMA_JSON: &str = include_str!("../schema/scorecard.schema.json");
#[cfg(feature = "web")]
const WEB_SCORECARD_SCHEMA_JSON: &str = include_str!("../schema/web-scorecard.schema.json");

fn main() {
    // Fix SIGPIPE handling so piping to head/grep works correctly.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    // Capture raw argv once for the JSON-mode sniff. `run()` re-reads it
    // for `format_invocation`, but the sniff has to happen before
    // `parse_argv` so clap-internal failures route through the JSON
    // envelope when the user asked for JSON.
    let raw_argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let json_mode = json_error::json_mode_in_argv(&raw_argv);
    let help = argv::help_command(&inject_default_subcommand(raw_argv.iter().cloned()));
    let rerun = verbose_rerun(&raw_argv);

    let token_on_stdin = raw_argv.iter().any(|arg| arg == "--token-stdin");

    // In JSON mode a panic's message and location reach its row or the envelope
    // below, and raw panic text would break the stderr stream the envelope is
    // written to, unless `--verbose` asked for more than the envelope.
    agentnative::panics::keep_locations(!json_mode);

    let code = match catch_unwind(AssertUnwindSafe(|| run(raw_argv))) {
        Ok(Ok(code)) => code,
        Ok(Err(e)) => {
            if json_mode {
                let envelope = json_error::render_error(
                    "runtime",
                    "app-error",
                    &e.to_string(),
                    2,
                    &json_error::NextStep::show_help(help),
                );
                eprintln!("{envelope}");
            } else {
                eprintln!("error: {e}");
            }
            2
        }
        Err(panic) => {
            let message = format!("anc {ANC_VERSION} panicked: {}", describe(&*panic));
            let step = json_error::NextStep::report_bug(rerun, token_on_stdin);
            if json_mode {
                let envelope = json_error::render_error(
                    "runtime",
                    "panic",
                    &message,
                    EXIT_COULD_NOT_CHECK,
                    &step,
                );
                eprintln!("{envelope}");
            } else {
                let run_it = step.command.or(step.template).unwrap_or_default();
                eprintln!(
                    "error: {message}\nThis is a bug in anc. Run `{run_it}` and report what it prints at {}",
                    json_error::ISSUE_TRACKER
                );
            }
            EXIT_COULD_NOT_CHECK
        }
    };
    std::process::exit(code);
}

fn run(raw_argv: Vec<std::ffi::OsString>) -> Result<i32, AppError> {
    // Raw argv is captured by `main()` *before* `inject_default_subcommand`
    // rewrites bare paths into `audit <path>`, so the scorecard's
    // `run.invocation` reflects what the user actually typed (R4). The
    // injection rewrite is an internal detail; recording it would lie about
    // user intent.

    // JSON-mode sniff runs against raw argv, so clap-internal exits
    // (--help, --version, parse failures) can route through the JSON
    // envelope before clap drops back to its default text-rendering path.
    let json_mode = json_error::json_mode_in_argv(&raw_argv);

    let argv = inject_default_subcommand(raw_argv.iter().cloned());
    let cli = match Cli::parse_argv(&argv) {
        Ok(cli) => cli,
        Err(e) => return Ok(handle_clap_error(e, json_mode, &argv)),
    };
    if cli.verbose {
        agentnative::panics::print_panics();
    }
    #[cfg(feature = "panic-probe")]
    agentnative::panics::probe("run");

    // --quiet is global (visible in top-level --help for agent discoverability)
    let quiet = cli.quiet;
    let json_alias = cli.json;
    let verbose = cli.verbose;

    // `--examples` is an early-exit affordance for agents that want the
    // curated invocation block without parsing the full --help body. Works
    // in both text and JSON modes; pairs with the `after_help` examples
    // section so the same content is reachable two ways.
    if cli.examples {
        emit_examples(json_mode || json_alias);
        return Ok(0);
    }

    // JSON mode keeps stderr to one envelope, and a next step can add `--verbose` to it.
    if verbose && !quiet && !json_mode && !json_alias {
        eprintln!(
            "verbose: anc {ANC_VERSION} starting; raw argv has {} tokens",
            raw_argv.len()
        );
    }

    // Bare invocation (no args at all) is handled by clap's arg_required_else_help.
    // A flag-only invocation like `anc -q` parses successfully with `command =
    // None` — render help to stderr and exit 2 to mirror clap's contract.
    let (
        path,
        command,
        binary_only,
        bin,
        repo,
        source_only,
        principle,
        output,
        include_tests,
        jobs,
        audit_profile,
    ) = match cli.command {
        Some(Commands::Audit {
            path,
            command,
            binary,
            bin,
            repo,
            source,
            principle,
            output,
            include_tests,
            jobs,
            audit_profile,
        }) => (
            path,
            command,
            binary,
            bin,
            repo,
            source,
            principle,
            output,
            include_tests,
            jobs.and_then(|n| std::num::NonZeroUsize::new(n.into())),
            audit_profile,
        ),
        Some(Commands::Completions { shell }) => {
            let mut cmd = <Cli as clap::CommandFactory>::command();
            completions::write(shell, &mut cmd, "anc", &mut std::io::stdout())?;
            return Ok(0);
        }
        #[cfg(feature = "web")]
        Some(Commands::Web {
            target,
            site_type,
            check,
            external_dns,
            no_external_dns,
            no_follow,
            ca_cert,
            token_stdin,
            token_host,
            output,
        }) => {
            return run_web(WebRun {
                target,
                site_type,
                check,
                external_dns,
                no_external_dns,
                follow_declarations: !no_follow,
                ca_cert,
                token_stdin,
                token_host,
                // Routing inserts one token, so equal lengths mean `web` was typed.
                web_typed: argv.len() == raw_argv.len(),
                argv: raw_argv.clone(),
                output: if json_alias {
                    OutputFormat::Json
                } else {
                    output
                },
                quiet,
                verbose,
                color: cli.color,
            });
        }
        Some(Commands::Emit { artifact }) => {
            return run_emit(artifact);
        }
        Some(Commands::Skill { cmd }) => {
            return run_skill(cmd, json_alias);
        }
        None => {
            if json_mode || json_alias {
                let envelope = json_error::render_error(
                    "usage",
                    "missing-subcommand",
                    "no subcommand provided; run with --help for usage",
                    2,
                    &json_error::NextStep::show_help(String::from("anc --help")),
                );
                eprintln!("{envelope}");
            } else {
                let mut cmd = <Cli as clap::CommandFactory>::command();
                eprintln!("{}", cmd.render_help());
            }
            return Ok(2);
        }
    };

    // Run-level timing starts at the top of the Audit arm (R4): wall-clock
    // milliseconds and an RFC 3339 UTC timestamp. We use `OffsetDateTime` for
    // formatting only — duration math goes through `Instant` which is
    // monotonic and unaffected by wall-clock adjustments.
    let start_instant = Instant::now();
    let started_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| String::from("1970-01-01T00:00:00Z"));

    // The top-level `--json` global flag short-circuits to JSON output
    // regardless of what `--output` was set to. Both flags resolving to the
    // same subcommand get coalesced here so the rest of the audit arm sees
    // a single OutputFormat.
    let output = if json_alias {
        OutputFormat::Json
    } else {
        output
    };

    let json_output = matches!(output, OutputFormat::Json);

    // --command resolves a binary from PATH and runs behavioral audits against
    // it. conflicts_with = "path" ensures only one of the two is provided.
    let command_name = command.clone();
    let resolved_path = match command {
        Some(name) => match resolve_command_on_path(&name)? {
            Some(found) => found,
            None => {
                let message = format!("command '{name}' not found on PATH");
                return Ok(unusable_target(
                    "command-not-found",
                    &message,
                    ("command", &name),
                    &argv,
                    json_output,
                ));
            }
        },
        None => path.clone(),
    };

    let mut project = match Project::discover_with_tests(&resolved_path, include_tests) {
        Ok(project) => project,
        Err(error) => {
            let message = error.to_string();
            let (slug, given) = match error {
                DiscoverError::NotFound(given) => (
                    "path-not-found",
                    agentnative::project::missing_path_shown(&given),
                ),
                DiscoverError::NotExecutable(given) => {
                    ("path-not-executable", given.to_string_lossy().into_owned())
                }
                DiscoverError::Other(error) => return Err(AppError::ProjectDetection(error)),
            };
            return Ok(unusable_target(
                slug,
                &message,
                ("path", &given),
                &argv,
                json_output,
            ));
        }
    };
    for warning in &project.inventory.warnings {
        eprintln!("warning: {warning}");
    }
    if project.path.is_dir() {
        let candidates = &project.inventory.candidates;
        let selected = match select::select(candidates, &project.path, bin.as_deref()) {
            // Source audits run no binary, so several of them leave nothing
            // to choose between; the run proceeds with none graded.
            Err(Unselected::Ambiguous) if source_only => Ok(None),
            other => other,
        };
        match selected {
            Ok(Some(chosen)) => {
                let chosen = chosen.clone();
                project.grade(&chosen);
            }
            Ok(None) => project.anchor_ungraded(),
            Err(why) => {
                let rerun = argv::rerun_argv(&argv);
                let choices = select::choices(candidates, &project.path, &rerun);
                return Ok(report_unselected(&why, &choices, &rerun, json_output));
            }
        }
    } else if let Some(bin) = &bin {
        let mut extra = serde_json::Map::new();
        extra.insert("bin".into(), bin.as_str().into());
        return Ok(usage_error(
            "bin-needs-directory",
            "--bin chooses among the binaries a directory builds, and this target is already a binary; drop --bin, or pass the directory",
            &json_error::NextStep::rerun(format_invocation(&argv::rerun_argv(&argv))),
            extra,
            json_output,
        ));
    }
    let home = anc_toml::home_layer();
    if let Some(warning) = home.as_ref().and_then(anc_toml::HomeLayer::missing_warning) {
        eprintln!("warning: {warning}");
    }
    project.anc_config = anc_toml::load_for_target(&project.path, home.as_ref(), repo.as_deref());

    // Collect applicable audits based on flags and auto-detection
    let mut all_audits: Vec<Box<dyn Audit>> = Vec::new();

    let has_binary = project.runner.is_some();
    let has_language = project.language.is_some();

    if !source_only {
        if has_binary {
            all_audits.extend(all_behavioral_audits());
        } else if !project.inventory.unbuilt.is_empty() {
            let target_dirs: Vec<String> = project
                .inventory
                .target_dirs
                .iter()
                .map(|dir| select::relative_path(&project.path, dir))
                .collect();
            eprintln!(
                "warning: {}",
                unbuilt_warning(&project.inventory.unbuilt, &target_dirs, binary_only)
            );
        } else if binary_only {
            eprintln!("warning: --binary specified but no binary found");
        } else if has_language {
            eprintln!("warning: no binary found, running source audits only");
        }
    }

    // Translate the CLI-facing AuditProfile into the registry's
    // ExceptionCategory. Kept local so the registry stays CLI-agnostic.
    let exception_category: Option<ExceptionCategory> = audit_profile.map(Into::into);

    if !binary_only {
        let languages = project.languages();
        for lang in &languages {
            let source_audits = all_source_audits(*lang);
            let runnable: Vec<&dyn Audit> = source_audits
                .iter()
                .map(AsRef::as_ref)
                .filter(|audit| {
                    audit.applicable(&project)
                        && !exception_category.is_some_and(|cat| suppresses(audit.id(), cat))
                })
                .collect();
            audits::source::pass::prepare(&project, *lang, &runnable, jobs);
            all_audits.extend(source_audits);
        }
        if languages.is_empty() && source_only {
            eprintln!("warning: --source specified but no language detected");
        }
    }

    // Project audits — always collected when path is a directory and not binary-only
    if !binary_only && project.path.is_dir() {
        all_audits.extend(all_project_audits());
    }

    adopt_orphans();

    // Run audits. When an audit_profile is set, audits whose IDs appear in
    // the suppression table short-circuit to Skip with structured evidence
    // — they still appear in `results[]` so the scorecard shows what was
    // excluded and why.
    let mut results: Vec<AuditResult> = Vec::new();
    for audit in &all_audits {
        if !audit.applicable(&project) {
            continue;
        }
        if let Some(cat) = exception_category
            && suppresses(audit.id(), cat)
        {
            results.push(AuditResult {
                id: audit.id().to_string(),
                label: audit.label().to_string(),
                group: audit.group(),
                layer: audit.layer(),
                status: AuditStatus::Skip(format!(
                    "{SUPPRESSION_EVIDENCE_PREFIX}{}",
                    cat.as_kebab_case()
                )),
                confidence: Confidence::High,
                mitigation: None,
                config_hint: None,
                row_statuses: Vec::new(),
                pass_evidence: None,
            });
            continue;
        }
        let ran = catch_unwind(AssertUnwindSafe(|| {
            #[cfg(feature = "panic-probe")]
            agentnative::panics::probe(audit.id());
            audit.run(&project)
        }));
        // A debug build ends the run: a `debug_assert!` that fires under a test's
        // fixture audit has to fail that test, which one `error` row among dozens
        // may not.
        let ran = ran.unwrap_or_else(|panic| {
            if cfg!(debug_assertions) {
                std::panic::resume_unwind(panic);
            }
            Err(anyhow::anyhow!("panic: {}", describe(&*panic)))
        });
        let result = match ran {
            Ok(r) => r,
            Err(e) => AuditResult {
                id: audit.id().to_string(),
                label: audit.label().to_string(),
                group: audit.group(),
                layer: audit.layer(),
                status: AuditStatus::Error(e.to_string()),
                confidence: Confidence::High,
                mitigation: None,
                config_hint: None,
                row_statuses: Vec::new(),
                pass_evidence: None,
            },
        };
        results.push(result);
    }
    let mut results = audits::source::merge_shared(results);

    // Filter by principle number
    if let Some(p) = principle {
        results.retain(|r| matches_principle(&r.group, p));
    }

    // Compute audience from the 4 signal audits. Read-only over results;
    // Returns None when any signal audit is missing from the vector — the
    // suppression loop above is the usual reason signal audits drop out
    // (e.g., human-tui suppresses `p1-non-interactive`).
    let audience_label = audience::classify(&results);
    let audit_profile_label = exception_category.map(|c| c.as_kebab_case().to_string());

    // Fan the raw probe results out to per-requirement rows (an audit that
    // covers no requirement keeps one row under its own id) and apply
    // antecedent propagation — the same pipeline `build_scorecard` runs for
    // JSON. The text renderer, the badge, and the exit code all read this
    // projected set, so every surface agrees on the row set, counts, score,
    // and status. JSON re-derives the identical set inside `format_json`
    // from the raw results plus catalog; `audience` above stays on the raw
    // probe results because signal classification keys on probe audit ids.
    let per_row: Vec<AuditResult> = build_row_results(&results, &all_audits)
        .into_iter()
        .map(|(row, _audit_id)| row)
        .collect();

    // Format output. `format_json` needs the audit catalog so it can map
    // result IDs back to the requirements each audit covers, plus the
    // run-level metadata (`tool`, `anc`, `run`, `target`). For text mode
    // we still need the tool slug so the badge hint can render the
    // canonical embed URL — derive it cheaply (no version probe) and
    // hand it to `compute_badge`.
    let output_str = match output {
        OutputFormat::Text => {
            let tool_name = derive_tool_name(command_name.as_deref(), &project);
            let badge = compute_badge(&per_row, &tool_name);
            let opts = TextOptions {
                raw: cli.raw,
                color: color::should_color(cli.color),
            };
            format_text(&per_row, quiet, Some(&badge), opts)
        }
        OutputFormat::Json => {
            let target = build_target_info(command_name.as_deref(), &project);
            let tool = build_tool_info(command_name.as_deref(), &project);
            let invocation = format_invocation(&raw_argv);
            let duration_ms =
                u64::try_from(start_instant.elapsed().as_millis()).unwrap_or(u64::MAX);
            let metadata = RunMetadata {
                tool,
                anc: AncInfo {
                    version: ANC_VERSION,
                },
                run: RunInfo {
                    invocation,
                    started_at,
                    duration_ms,
                    platform: PlatformInfo {
                        os: std::env::consts::OS,
                        arch: std::env::consts::ARCH,
                    },
                },
                target,
            };
            format_json(
                &results,
                &all_audits,
                audience_label,
                audit_profile_label,
                metadata,
            )
        }
    };
    output::emit(&output_str);

    Ok(exit_code(&per_row))
}

/// Curated invocation block — same content as the top-level `after_help`
/// `Examples:` section, exposed via `--examples` so agents can fetch it
/// without parsing the full --help body. JSON mode wraps the block in the
/// shared envelope shape so structured consumers see the same payload key
/// (`data`) they get from `--help --output json`.
const EXAMPLES_BLOCK: &str = "\
Examples:
  anc audit .                                  # default: project at cwd
  anc audit . --output json                    # JSON envelope (agent-friendly)
  anc audit . --output json --principle 2      # filter to P2 (Structured Output)
  anc audit --command rg                       # PATH-resolved binary
  anc audit ./target/release/anc --binary      # behavioral audits only
  anc emit coverage-matrix                     # emit the spec coverage matrix
  anc emit schema                              # print the scorecard JSON Schema
  anc skill install claude_code                # install the bundle to a host
  anc emit schema | jq '.title'                # inspect the scorecard schema
";

#[cfg(feature = "web")]
const WEB_EXAMPLES: &str = "\
  anc web localhost:8787                       # audit a website, from this machine
  anc web anc.dev --output json                # the web scorecard for agents
";
#[cfg(not(feature = "web"))]
const WEB_EXAMPLES: &str = "";

fn emit_examples(json_mode: bool) {
    let block = format!("{EXAMPLES_BLOCK}{WEB_EXAMPLES}");
    if json_mode {
        output::emit_line(&json_error::render_help(&block));
    } else {
        output::emit(&block);
    }
}

/// Convert a `clap::Error` into an exit code, emitting either clap's default
/// rendering (text mode) or a JSON envelope (`--output json` / `--json`).
///
/// Clap exits the process internally when `--help` / `--version` are passed
/// to `parse_from`, so the JSON-mode contract can only be honored by routing
/// through `Cli::parse_argv` and rebuilding the envelope here. Help and
/// version map to `{"kind":"help"|"version", ...}` envelopes; every other
/// error variant maps to `{"kind":"usage", "error":<slug>, "message":...}`.
///
/// Exit codes mirror clap's defaults: help / version exit `0`, every other
/// failure exits `2` (matches `p2-must-structured-exit-codes`).
fn handle_clap_error(error: clap::Error, json_mode: bool, argv: &[std::ffi::OsString]) -> i32 {
    use clap::error::ErrorKind as K;
    match error.kind() {
        K::DisplayHelp => {
            if json_mode {
                output::emit_line(&json_error::render_help(&error.to_string()));
            } else {
                let _ = error.print();
            }
            0
        }
        K::DisplayVersion => {
            if json_mode {
                output::emit_line(&json_error::render_version("anc", ANC_VERSION));
            } else {
                let _ = error.print();
            }
            0
        }
        K::DisplayHelpOnMissingArgumentOrSubcommand => {
            if json_mode {
                let envelope = json_error::render_error(
                    "usage",
                    "missing-subcommand",
                    "no subcommand provided; run with --help for usage",
                    2,
                    &json_error::NextStep::show_help(argv::help_command(argv)),
                );
                eprintln!("{envelope}");
            } else {
                let _ = error.print();
            }
            2
        }
        kind => {
            let misrouted = argv::misrouted_flag_hint(&error, argv);
            if json_mode {
                let (envelope_kind, slug) = json_error::classify_clap_error(kind);
                // `clap::Error::to_string()` includes its rendered template
                // (Usage / hint lines). For the JSON envelope, distill to
                // the first non-empty line so consumers see the actionable
                // summary without the multi-line template noise.
                let raw = error.to_string();
                let first_line = raw
                    .lines()
                    .find_map(|l| {
                        let t = l.trim_start_matches("error: ").trim();
                        (!t.is_empty()).then_some(t)
                    })
                    .unwrap_or(&raw);
                let message = match &misrouted {
                    Some(hint) => format!("{first_line}; {hint}"),
                    None => first_line.to_string(),
                };
                let envelope = json_error::render_error_with(
                    envelope_kind,
                    slug,
                    &message,
                    2,
                    &json_error::NextStep::show_help(argv::help_command(argv)),
                    json_error::clap_offending_fields(&error),
                );
                eprintln!("{envelope}");
            } else {
                let _ = error.print();
                if let Some(hint) = misrouted {
                    eprintln!("{hint}");
                }
            }
            2
        }
    }
}

/// Classify what `anc audit` was pointed at into structured `target` metadata.
/// Three modes: `command` (PATH-resolved), `binary` (file argument), `project`
/// (directory argument).
///
/// `path` is the **basename** of the resolved target — the directory name in
/// project mode, the file name in binary mode. Absolute paths from
/// `Project::discover`'s canonicalization would leak operator PII (home-dir
/// username, org/employer dir structure) into committed scorecards, README
/// badge URLs, and any agent-posted artifact. The basename carries the only
/// signal a consumer needs (matches the slug used by `tool.name` and the
/// `/score/<slug>` URL); anything richer is information leakage with no
/// compensating use. For pathological paths where `file_name()` returns
/// `None` (e.g. `/`), `path` falls back to `null` per the always-present
/// null contract.
fn build_target_info(command_name: Option<&str>, project: &Project) -> TargetInfo {
    match command_name {
        Some(name) => TargetInfo {
            kind: "command".into(),
            path: None,
            command: Some(name.to_string()),
        },
        None if project.path.is_dir() => TargetInfo {
            kind: "project".into(),
            path: basename_string(&project.path),
            command: None,
        },
        None => TargetInfo {
            kind: "binary".into(),
            path: basename_string(&project.path),
            command: None,
        },
    }
}

/// Return the basename of `path` as an owned `String`, or `None` if the path
/// has no file-name component (e.g. `/`, `..`). Uses `to_string_lossy` so
/// non-UTF-8 path components round-trip with replacement characters rather
/// than vanishing.
fn basename_string(path: &std::path::Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Slug derivation used by both `build_tool_info` (JSON `tool.name`) and the
/// text-mode badge hint. The fallback chain mirrors how the site's
/// `registry.yaml` keys tools — the binary name is canonical, the directory
/// basename is the last resort. Reads the manifest synchronously (no
/// subprocess probe), so it remains cheap.
///
/// Fallbacks, in order:
///
/// 1. `command_name` when `--command <name>` was passed.
/// 2. Binary basename from `project.binary_paths[0]`.
/// 3. Manifest package name (`[package].name` in `Cargo.toml`,
///    `[project].name` in `pyproject.toml`).
/// 4. Project directory basename.
///
/// The previous shape (directory-basename only) produced 404-bound badge URLs
/// for any tool whose registered slug differed from its directory name. See
/// `.context/compound-engineering/todos/023-pending-p1-derive-tool-name-uses-dir-basename-not-registry-slug.md`
/// on `dev` for the bug context this addresses.
fn derive_tool_name(command_name: Option<&str>, project: &Project) -> String {
    derive_tool_name_inner(
        command_name,
        project
            .binary_paths
            .first()
            .map(std::path::PathBuf::as_path),
        project.manifest_path.as_deref(),
        &project.path,
    )
}

/// Pure core of `derive_tool_name`. Takes the four inputs verbatim so unit
/// tests can exercise the fallback chain without constructing a `Project`.
fn derive_tool_name_inner(
    command_name: Option<&str>,
    binary_path: Option<&std::path::Path>,
    manifest_path: Option<&std::path::Path>,
    project_path: &std::path::Path,
) -> String {
    if let Some(cmd) = command_name {
        return cmd.to_string();
    }
    if let Some(bin) = binary_path
        .and_then(std::path::Path::file_name)
        .and_then(|n| n.to_str())
    {
        return bin.to_string();
    }
    if let Some(name) = manifest_path.and_then(read_manifest_name) {
        return name;
    }
    project_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(String::from)
        .unwrap_or_default()
}

/// Build the scorecard's `tool` block. `name` is always present (deterministic
/// from path / command name). `binary` is the executable basename when one
/// exists. `version` is best-effort: project-mode prefers the manifest version,
/// command/binary mode probes `<bin> --version` / `<bin> -V`. Any failure
/// yields `null` rather than aborting the run.
fn build_tool_info(command_name: Option<&str>, project: &Project) -> ToolInfo {
    let name = derive_tool_name(command_name, project);
    let (binary, version_seed) = match command_name {
        Some(cmd) => {
            // Command mode: binary echoes the user-supplied name (NOT the
            // resolved path — we don't want to leak /usr/local/bin/foo as
            // the binary identifier).
            (Some(cmd.to_string()), None)
        }
        None => {
            if project.path.is_dir() {
                let manifest_version = project
                    .manifest_path
                    .as_deref()
                    .and_then(read_manifest_version);
                let binary_name = project
                    .binary_paths
                    .first()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(String::from);
                (binary_name, manifest_version)
            } else {
                // Binary file passed directly.
                (Some(name.clone()), None)
            }
        }
    };

    // Manifest version takes precedence; fall back to the binary self-report.
    let version = version_seed.or_else(|| probe_tool_version(project));

    ToolInfo {
        name,
        binary,
        version,
    }
}

/// Best-effort `<binary> --version` probe, then each short alias the help
/// declares on its `--version` definition. A flag the version audit already
/// ran is read from the project runner's cache; any other flag runs through a
/// fresh `BinaryRunner` with a tighter 2-second timeout (the version probe is
/// one-shot, not an audit).
///
/// Self-spawn guard: comparing the resolved binary path to `current_exe()`
/// declines the probe when `anc` is asked to score itself. Without this,
/// `anc audit --command anc` would recursively score `anc` — bounded only by
/// `arg_required_else_help` in `Cli`. Belt-and-suspenders.
fn probe_tool_version(project: &Project) -> Option<String> {
    let binary = project.binary_paths.first()?;

    if let Ok(self_exe) = std::env::current_exe()
        && let (Ok(a), Ok(b)) = (binary.canonicalize(), self_exe.canonicalize())
        && a == b
    {
        // Both paths canonicalized (Project::discover canonicalizes; the OS
        // resolves current_exe). Direct comparison is the right primitive.
        return None;
    }

    let runner = BinaryRunner::new(binary.clone(), Duration::from_secs(2)).ok()?;
    let first_line = |flag: &str| {
        let result = project
            .runner
            .as_ref()
            .and_then(|r| r.cached(&[flag], &[]))
            .unwrap_or_else(|| runner.run(&[flag], &[]));
        if !matches!(result.status, RunStatus::Ok) || result.exit_code != Some(0) {
            return None;
        }
        let line = result.stdout.lines().next()?.trim();
        (!line.is_empty()).then(|| line.to_string())
    };
    first_line("--version").or_else(|| {
        declared_short_aliases(project.help_output()?)
            .into_iter()
            .find_map(first_line)
    })
}

/// Read `package.version` from a Cargo.toml or `project.version` from a
/// pyproject.toml. Returns `None` for unreadable / unparseable / missing-field
/// cases — the version probe falls through to the binary self-report.
fn read_manifest_version(manifest: &std::path::Path) -> Option<String> {
    let content = std::fs::read_to_string(manifest).ok()?;
    let parsed: toml::Value = content.parse().ok()?;

    // Cargo.toml: [package] version = "...".
    if let Some(v) = parsed
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
    {
        return Some(v.to_string());
    }
    // pyproject.toml: [project] version = "...".
    if let Some(v) = parsed
        .get("project")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
    {
        return Some(v.to_string());
    }
    None
}

fn read_manifest_name(manifest: &std::path::Path) -> Option<String> {
    let content = std::fs::read_to_string(manifest).ok()?;
    let parsed: toml::Value = content.parse().ok()?;

    if let Some(v) = parsed
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
    {
        return Some(v.to_string());
    }
    if let Some(v) = parsed
        .get("project")
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
    {
        return Some(v.to_string());
    }
    None
}

/// Print why a directory audit cannot choose its binary, with the command
/// that grades each candidate, and return the usage-error exit code.
fn report_unselected(
    why: &Unselected,
    choices: &[Choice],
    rerun: &[std::ffi::OsString],
    json: bool,
) -> i32 {
    let mut extra = serde_json::Map::new();
    let (slug, message) = match why {
        Unselected::Ambiguous => (
            "binary-ambiguous",
            format!(
                "found {} built binaries here, and anc grades one per run; run one of these",
                choices.len()
            ),
        ),
        Unselected::Unknown(bin) => {
            extra.insert("bin".into(), bin.as_str().into());
            (
                "unknown-bin",
                format!("--bin {bin} names none of the binaries built here; run one of these"),
            )
        }
    };
    if json {
        extra.insert(
            "candidates".into(),
            serde_json::to_value(choices).unwrap_or_default(),
        );
        let template = format!("{} --bin <name>", format_invocation(rerun));
        eprintln!(
            "{}",
            json_error::render_error_with(
                "usage",
                slug,
                &message,
                2,
                &json_error::NextStep::choose_bin(template),
                extra,
            )
        );
    } else {
        eprintln!("error: {message}\n");
        let width = choices.iter().map(|c| c.command.len()).max().unwrap_or(0);
        for choice in choices {
            eprintln!(
                "  {:width$}  # {}, {}",
                choice.command, choice.package, choice.path
            );
        }
        eprintln!("\n{}", audit_usage());
    }
    2
}

/// Print a usage error found after argument parsing and return its exit
/// code, in the same shapes clap's own usage errors take.
fn usage_error(
    slug: &str,
    message: &str,
    next_step: &json_error::NextStep,
    extra: serde_json::Map<String, serde_json::Value>,
    json: bool,
) -> i32 {
    if json {
        eprintln!(
            "{}",
            json_error::render_error_with("usage", slug, message, 2, next_step, extra)
        );
    } else {
        eprintln!("error: {message}\n\n{}", audit_usage());
    }
    2
}

/// Print why `anc audit` cannot use its target, with the value the caller
/// passed as `(key, value)`, and return the usage-error exit code.
fn unusable_target(
    slug: &str,
    message: &str,
    (key, value): (&str, &str),
    argv: &[std::ffi::OsString],
    json: bool,
) -> i32 {
    let mut extra = serde_json::Map::new();
    extra.insert(key.into(), value.into());
    usage_error(
        slug,
        message,
        &json_error::NextStep::audit_fix_target(argv::help_command(argv)),
        extra,
        json,
    )
}

fn audit_usage() -> String {
    let mut cli = <Cli as clap::CommandFactory>::command();
    cli.build();
    cli.find_subcommand_mut("audit")
        .map(|audit| audit.render_usage().to_string())
        .unwrap_or_default()
}

/// The no-binary warning when packages declare bins that are not built,
/// naming the cargo target directories searched for the Rust ones.
fn unbuilt_warning(names: &[String], target_dirs: &[String], binary_only: bool) -> String {
    let outcome = if binary_only {
        "nothing to audit with --binary"
    } else {
        "running source and project audits only"
    };
    let quoted: Vec<String> = target_dirs.iter().map(|dir| format!("`{dir}`")).collect();
    let searched = match quoted.as_slice() {
        [] => String::new(),
        [one] => format!(" (searched cargo's target directory {one})"),
        many => format!(" (searched cargo's target directories {})", many.join(", ")),
    };
    format!(
        "no binary here is built: the packages declare {}{searched}. To grade one, build it, audit a built binary by path (`anc audit <path>`), or audit an installed one (`anc audit --command <name>`); {outcome}",
        names.join(", ")
    )
}

/// Resolve a command name to an absolute path by shelling out to `which`
/// (Unix) or `where` (Windows), or `None` when the name is not on PATH.
/// Subsequent `Project::discover()` validates that the resolved path is an
/// executable file.
fn resolve_command_on_path(name: &str) -> Result<Option<std::path::PathBuf>, AppError> {
    let locator = if cfg!(windows) { "where" } else { "which" };

    let output = withhold_anc_secrets(&mut std::process::Command::new(locator))
        .arg(name)
        .output()
        .map_err(|e| {
            AppError::ProjectDetection(anyhow::anyhow!("failed to invoke `{locator}`: {e}"))
        })?;

    if !output.status.success() {
        return Ok(None);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    // `which` and `where` both print one match per line; take the first.
    let first = stdout.lines().next().map(str::trim).unwrap_or("");
    Ok((!first.is_empty()).then(|| std::path::PathBuf::from(first)))
}

fn run_skill(cmd: SkillCmd, json_alias: bool) -> Result<i32, AppError> {
    match cmd {
        SkillCmd::Install {
            host,
            all,
            dry_run,
            output,
        } => {
            // Top-level `--json` overrides the per-subcommand `--output` enum.
            let output = if json_alias {
                OutputFormat::Json
            } else {
                output
            };
            skill_install::run_install_multi(host, all, dry_run, output)
        }
        SkillCmd::Update {
            host,
            all,
            dry_run,
            output,
        } => {
            let output = if json_alias {
                OutputFormat::Json
            } else {
                output
            };
            skill_install::run_update_multi(host, all, dry_run, output)
        }
    }
}

fn run_emit(artifact: EmitKind) -> Result<i32, AppError> {
    match artifact {
        EmitKind::CoverageMatrix {
            out,
            json_out,
            check,
        } => {
            let catalog = audits::all_audits_catalog();

            // Dangling `covers()` references are a registry bug — surface
            // them before writing artifacts so CI catches the regression
            // at `render --check` time too.
            let dangling = matrix::dangling_cover_ids(&catalog);
            if !dangling.is_empty() {
                for (audit_id, req_id) in &dangling {
                    eprintln!("error: audit `{audit_id}` covers unknown requirement `{req_id}`");
                }
                return Err(AppError::ProjectDetection(anyhow::anyhow!(
                    "registry drift: {} dangling requirement reference(s)",
                    dangling.len()
                )));
            }

            let m = matrix::build(&catalog);
            let rendered_md = matrix::render_markdown(&m);
            let rendered_json = matrix::render_json(&m);

            if check {
                // Drift mode: compare rendered output to committed artifacts.
                // Fail with actionable evidence so CI points the operator at
                // `anc emit coverage-matrix` as the fix.
                let existing_md = std::fs::read_to_string(&out).unwrap_or_default();
                let existing_json = std::fs::read_to_string(&json_out).unwrap_or_default();
                let md_matches = normalize_trailing_newline(&existing_md)
                    == normalize_trailing_newline(&rendered_md);
                let json_matches = normalize_trailing_newline(&existing_json)
                    == normalize_trailing_newline(&rendered_json);
                if !md_matches {
                    eprintln!(
                        "error: {} is out of date; run `anc emit coverage-matrix`",
                        out.display()
                    );
                }
                if !json_matches {
                    eprintln!(
                        "error: {} is out of date; run `anc emit coverage-matrix`",
                        json_out.display()
                    );
                }
                return Ok(if md_matches && json_matches { 0 } else { 2 });
            }

            if let Some(parent) = out.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| {
                    AppError::ProjectDetection(anyhow::anyhow!(
                        "creating parent dir for {}: {e}",
                        out.display()
                    ))
                })?;
            }
            if let Some(parent) = json_out.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| {
                    AppError::ProjectDetection(anyhow::anyhow!(
                        "creating parent dir for {}: {e}",
                        json_out.display()
                    ))
                })?;
            }
            std::fs::write(&out, &rendered_md).map_err(|e| {
                AppError::ProjectDetection(anyhow::anyhow!("writing {}: {e}", out.display()))
            })?;
            std::fs::write(&json_out, &rendered_json).map_err(|e| {
                AppError::ProjectDetection(anyhow::anyhow!("writing {}: {e}", json_out.display()))
            })?;
            eprintln!(
                "wrote {} ({} rows) and {}",
                out.display(),
                m.rows.len(),
                json_out.display()
            );
            Ok(0)
        }
        EmitKind::Schema => {
            output::emit(SCORECARD_SCHEMA_JSON);
            Ok(0)
        }
        #[cfg(feature = "web")]
        EmitKind::WebChecks => {
            output::emit(&web_emit::render_checks());
            Ok(0)
        }
        #[cfg(feature = "web")]
        EmitKind::WebSchema => {
            output::emit(WEB_SCORECARD_SCHEMA_JSON);
            Ok(0)
        }
        #[cfg(feature = "web")]
        EmitKind::WebRemediation => {
            output::emit(&web_emit::render_remediation());
            Ok(0)
        }
    }
}

/// Everything `anc web` was asked for, after the global flags fold in.
#[cfg(feature = "web")]
struct WebRun {
    target: String,
    site_type: Option<SiteType>,
    check: Option<String>,
    external_dns: bool,
    no_external_dns: bool,
    follow_declarations: bool,
    ca_cert: Vec<std::path::PathBuf>,
    token_stdin: bool,
    /// The host `--token-host` binds the token to, as typed.
    token_host: Option<String>,
    /// Whether the user typed `web`, rather than a bare target that argv
    /// routing sent here. A sniffed token can be a typo, so it must not
    /// reach for a credential.
    web_typed: bool,
    /// The invocation as typed, for a next step that repeats it.
    argv: Vec<std::ffi::OsString>,
    output: OutputFormat,
    quiet: bool,
    verbose: bool,
    color: ColorChoice,
}

#[cfg(feature = "web")]
impl WebRun {
    fn invocation(&self) -> render::Invocation<'_> {
        render::Invocation {
            argv: &self.argv,
            target: &self.target,
            web_typed: self.web_typed,
            quiet_env: std::env::var_os(agentnative::cli::QUIET_ENV).is_some(),
        }
    }
}

/// Emit a dead end: the structured envelope on stderr in JSON mode, the
/// problem plus its cause and next action in text mode. Stdout carries
/// nothing, so a JSON consumer's parse of stdout never sees half a
/// scorecard.
#[cfg(feature = "web")]
fn emit_web_failure(failure: &render::Failure, json: bool) -> i32 {
    if json {
        let mut offending = serde_json::Map::new();
        offending.insert("argument".into(), failure.argument.into());
        offending.insert("value".into(), failure.value.clone().into());
        if let Some(successor) = failure.successor {
            offending.insert("successor".into(), successor.into());
        }
        eprintln!(
            "{}",
            json_error::render_error_with(
                failure.kind(),
                failure.slug,
                &failure.message,
                failure.exit_code,
                &failure.next_step,
                offending,
            )
        );
    } else {
        eprint!("{}", render::format_failure(failure));
    }
    failure.exit_code
}

/// `anc web <target>`: probe the target from this machine and report.
#[cfg(feature = "web")]
fn run_web(run: WebRun) -> Result<i32, AppError> {
    let json = matches!(run.output, OutputFormat::Json);

    // The id is validated against the compiled registry before any
    // connection, so a typo costs nothing and names the reader that lists
    // the real ids.
    if let Some(id) = run.check.as_deref()
        && check_by_id(id).is_none()
    {
        return Ok(emit_web_failure(&render::unknown_check_failure(id), json));
    }

    // Every `--ca-cert` file is read and checked as a trust root before any
    // connection, so a typo'd path or a key file passed by mistake costs
    // nothing and names the file.
    let mut ca_certs = Vec::new();
    for path in &run.ca_cert {
        match trust::load_ca_file(path) {
            Ok(certs) => ca_certs.extend(certs),
            Err(reason) => {
                return Ok(emit_web_failure(
                    &render::ca_cert_failure(path, &reason),
                    json,
                ));
            }
        }
    }

    let credential = {
        use std::io::IsTerminal as _;
        let stdin = std::io::stdin();
        let is_terminal = stdin.is_terminal();
        let env_token = if run.web_typed {
            std::env::var_os(WEB_TOKEN_ENV)
        } else {
            None
        };
        match read_token(run.token_stdin, env_token, &mut stdin.lock(), is_terminal) {
            Ok(credential) => credential,
            Err(error) => return Ok(emit_web_failure(&render::token_failure(&error), json)),
        }
    };

    let token_source = credential.as_ref().map(|_| {
        if run.token_stdin {
            TokenSource::Stdin
        } else {
            TokenSource::Env
        }
    });
    let token_binding = match read_token_binding(
        token_source,
        run.token_host.as_deref(),
        std::env::var_os(WEB_TOKEN_HOST_ENV).as_deref(),
    ) {
        Ok(binding) => binding,
        Err(error) => return Ok(emit_web_failure(&render::token_host_failure(&error), json)),
    };

    let scheme_less = !web_target::names_a_scheme(&run.target);
    let normalized = match web_target::normalize_target(&run.target) {
        Ok(url) => url,
        Err(reason) => {
            return Ok(emit_web_failure(
                &render::invalid_target_failure(&run.target, &reason),
                json,
            ));
        }
    };
    let defaulted_https = scheme_less && normalized.starts_with("https://");

    let transport = Arc::new(UreqTransport::with_trust(
        AUDIT_USER_AGENT,
        proxy::proxy_from_env(),
        trust::TrustConfig::new(ca_certs),
    ));
    // A quiet run shows no note and cannot be verbose, so nothing would read the
    // answer.
    let contract_check = (!run.quiet).then(|| {
        if run.no_external_dns {
            PendingCheck::withheld()
        } else {
            PendingCheck::over(&normalized, Arc::clone(&transport))
        }
    });
    let resolver = transport.resolver();
    let fetch = FetchHandle::new(transport, resolver, AUDIT_USER_AGENT);
    let fetch = match credential {
        Some(credential) => fetch.with_credential(credential),
        None => fetch,
    };
    let handlers = Arc::new(default_handlers());
    let mut progress = render::StderrProgress::new();
    let show_progress = render::progress_enabled(run.quiet) && !json;
    if show_progress {
        eprintln!("auditing {normalized}");
    }

    let mut input = RunInput::new(&normalized, fetch, handlers);
    input.site_type = run.site_type.map(Into::into);
    input.spec_version = SPEC_VERSION.to_string();
    input.external_dns = run.external_dns;
    input.no_external_dns = run.no_external_dns;
    input.follow_declarations = run.follow_declarations;
    input.token_host = match &token_binding {
        Some(TokenBinding::Bound(host)) => Some(host.clone()),
        _ => None,
    };
    if show_progress {
        input.progress = Some(&mut progress);
    }

    let outcome = run_web_audit(input);
    if show_progress {
        progress.finish();
    }
    let report = match outcome {
        RunOutcome::Unreachable {
            reason,
            root_error,
            sibling,
            ..
        } => {
            let failure = render::no_answer_failure(
                root_error.as_deref().unwrap_or(""),
                &reason,
                &run.invocation(),
                &normalized,
                defaulted_https,
                sibling.as_deref(),
            );
            return Ok(emit_web_failure(&failure, json));
        }
        RunOutcome::Complete(report) => report,
    };

    if !run.web_typed {
        let mut notices = Vec::new();
        if !run.quiet {
            notices.push(render::routed_to_web_message(&run.invocation()));
        }
        // Outside the `-q` gate: a run that drops a credential with nothing said
        // reads as a site that refused it.
        if !run.token_stdin && std::env::var_os(WEB_TOKEN_ENV).is_some_and(|v| !v.is_empty()) {
            let host_set = std::env::var_os(WEB_TOKEN_HOST_ENV).is_some_and(|v| !v.is_empty());
            notices.push(render::token_not_read_message(
                WEB_TOKEN_ENV,
                &run.invocation(),
                host_set,
            ));
        }
        for notice in notices {
            eprintln!(
                "{}",
                render::warning_line(render::WarningCode::RoutedToWeb, &notice)
            );
        }
    }

    if let Some(not_sent) = &report.token_not_sent {
        let unbound = match &token_binding {
            Some(TokenBinding::Unbound(why)) => Some(why),
            _ => None,
        };
        eprintln!(
            "{}",
            render::warning_line(
                render::WarningCode::TokenNotSent,
                &render::token_not_sent_message(not_sent, unbound),
            )
        );
    }

    // The non-comparable note is a fact about the run, not about the
    // target, so it rides stderr in JSON mode and keeps stdout to the
    // scorecard alone.
    if json && let Some(note) = render::non_comparable_note(&report.unported) {
        eprintln!(
            "{}",
            render::warning_line(render::WarningCode::NonComparable, &note)
        );
    }

    // The contract check is the same kind of fact, and a `--check` row has no
    // report to carry it, so both of those forms put it on stderr.
    let contract = contract_check.map(PendingCheck::result);
    if (json || run.check.is_some())
        && let Some(contract) = contract
    {
        for line in contract.stderr_lines(run.verbose) {
            eprintln!("{line}");
        }
    }

    if let Some(id) = run.check.as_deref() {
        let Some(row) = report.scorecard.results.iter().find(|r| r.id == id) else {
            return Ok(emit_web_failure(&render::unknown_check_failure(id), json));
        };
        let code = render::exit_code(std::slice::from_ref(row));
        if json {
            output::emit(&to_wire_json(&report.scorecard));
        } else {
            output::emit(&render::format_check(row));
        }
        return Ok(code);
    }

    if json {
        output::emit(&to_wire_json(&report.scorecard));
    } else {
        let opts = render::RenderOptions {
            color: color::should_color(run.color),
            quiet: run.quiet,
            verbose: run.verbose,
            contract,
        };
        output::emit(&render::format_text(&report, opts));
    }
    Ok(render::exit_code(&report.scorecard.results))
}

fn normalize_trailing_newline(s: &str) -> &str {
    s.trim_end_matches('\n')
}

fn matches_principle(group: &AuditGroup, principle: u8) -> bool {
    // CodeQuality and ProjectStructure audits are cross-cutting — always include them.
    matches!(
        group,
        AuditGroup::CodeQuality | AuditGroup::ProjectStructure
    ) || matches!(
        (group, principle),
        (AuditGroup::P1, 1)
            | (AuditGroup::P2, 2)
            | (AuditGroup::P3, 3)
            | (AuditGroup::P4, 4)
            | (AuditGroup::P5, 5)
            | (AuditGroup::P6, 6)
            | (AuditGroup::P7, 7)
            | (AuditGroup::P8, 8)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "anc-derive-tool-name-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time after UNIX epoch")
                .as_nanos(),
        ));
        std::fs::create_dir_all(&p).expect("create test dir");
        p
    }

    #[test]
    fn command_mode_takes_command_name() {
        let dir = tmp("cmd");
        let got =
            derive_tool_name_inner(Some("ripgrep"), Some(Path::new("/usr/bin/rg")), None, &dir);
        assert_eq!(got, "ripgrep");
    }

    #[test]
    fn project_mode_prefers_binary_basename_over_manifest_and_dir() {
        let dir = tmp("project-with-binary");
        let manifest = dir.join("Cargo.toml");
        std::fs::write(
            &manifest,
            "[package]\nname = \"agentnative\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        let got = derive_tool_name_inner(
            None,
            Some(Path::new("target/release/anc")),
            Some(&manifest),
            &dir,
        );
        assert_eq!(got, "anc");
    }

    #[test]
    fn falls_back_to_cargo_package_name_when_binary_missing() {
        let dir = tmp("project-no-binary-cargo");
        let manifest = dir.join("Cargo.toml");
        std::fs::write(
            &manifest,
            "[package]\nname = \"my-tool\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        let got = derive_tool_name_inner(None, None, Some(&manifest), &dir);
        assert_eq!(got, "my-tool");
    }

    #[test]
    fn falls_back_to_pyproject_project_name_when_binary_missing() {
        let dir = tmp("project-no-binary-pyproject");
        let manifest = dir.join("pyproject.toml");
        std::fs::write(
            &manifest,
            "[project]\nname = \"py-tool\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        let got = derive_tool_name_inner(None, None, Some(&manifest), &dir);
        assert_eq!(got, "py-tool");
    }

    #[test]
    fn last_resort_uses_directory_basename() {
        let dir = tmp("last-resort");
        let got = derive_tool_name_inner(None, None, None, &dir);
        let basename = dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("tmp dir has a utf-8 basename")
            .to_string();
        assert_eq!(got, basename);
    }
}
