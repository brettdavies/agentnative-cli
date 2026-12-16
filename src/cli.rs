use std::ffi::OsString;

use clap::builder::{FalseyValueParser, Resettable};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum, ValueHint};
use clap_complete::Shell;

use crate::argv::{asks_quiet, asks_verbose};
use crate::principles::registry::ExceptionCategory;
use crate::skill_install::SkillHost;

/// The environment variable that stands in for `--quiet`.
pub const QUIET_ENV: &str = "AGENTNATIVE_QUIET";

/// Which bare tokens route to `web`, for both help texts. A macro so their
/// `concat!` can take it.
#[cfg(feature = "web")]
macro_rules! routing_rule {
    () => {
        "A bare token routes with a scheme; with a port on localhost, an IP address, or a
name under .internal, .home.arpa, .local or .lan; or, with or without a port, as a
dotted name on a top-level domain whose last label does not read as a file
extension. A path that exists always wins, so `anc ./anc.dev` audits the directory;
a directory named web needs `anc ./web`."
    };
}

/// The `long_about` paragraphs both builds share. A macro so their `concat!`
/// can take it.
macro_rules! long_about_tail {
    () => {
        "Default output format is text; color and progress affordances auto-detect the TTY and disappear when stdout is piped or redirected (NO_COLOR-compatible). Use `--verbose` / `-v` to escalate diagnostic detail when debugging unexpected results.

Input model: targets are passed as positional path arguments or via `--command <name>`. Stdin is not consumed; `-` is reserved and behaves like a literal filename rather than a stdin sentinel."
    };
}

#[derive(Parser)]
#[command(name = "anc", version)]
#[command(arg_required_else_help = true)]
#[cfg_attr(
    feature = "web",
    command(
        about = "Audits websites and CLIs for AI agent readiness",
        long_about = concat!("Audits websites and CLIs for AI agent readiness, from your own machine.

`anc audit` runs three layers of audits against a CLI: behavioral (spawn the binary and inspect output), source (ast-grep over Rust/Python files), and project (manifest, completions, bundle presence). `anc web` runs the anc.dev web-audit checks against a site. Each result is a scorecard you can read interactively (text mode) or pipe into another tool (`--output json`).

", long_about_tail!())
    )
)]
#[cfg_attr(
    not(feature = "web"),
    command(
        about = "Audits CLIs for AI agent readiness",
        long_about = concat!("Audits CLIs for AI agent readiness, from your own machine.

`anc audit` runs three layers of audits against a CLI: behavioral (spawn the binary and inspect output), source (ast-grep over Rust/Python files), and project (manifest, completions, bundle presence). Each result is a scorecard you can read interactively (text mode) or pipe into another tool (`--output json`).

", long_about_tail!())
    )
)]
#[cfg_attr(
    feature = "web",
    command(after_help = concat!("Examples:
  anc audit .                          # human scorecard for the current project
  anc audit . --output json            # JSON envelope for agents (--json works too)
  anc audit --command rg               # audit a PATH-resolved binary by name
  anc web localhost:8787               # audit a website, from this machine
  anc web anc.dev --output json        # the web scorecard for agents
  anc emit coverage-matrix             # emit the spec coverage matrix
  anc emit schema                      # print the scorecard JSON Schema
  anc skill install claude_code          # install the bundle into Claude Code

When the first argument is not a subcommand, one is inserted automatically —
`web` when the argument reads as a network target, `audit` otherwise:
  anc .                  ≡  anc audit .
  anc --command rg       ≡  anc audit --command rg
  anc anc.dev            ≡  anc web anc.dev
  anc localhost:8787     ≡  anc web localhost:8787
", routing_rule!(), "

Exit codes of `anc audit` and `anc web`:
  0  clean   1  warnings only   2  failures or usage error   3  could not check

Bare `anc` (no arguments) prints this help and exits 2 — a deliberate guard
that prevents recursive self-invocation when agentnative audits itself."))
)]
#[cfg_attr(
    not(feature = "web"),
    command(after_help = "Examples:
  anc audit .                          # human scorecard for the current project
  anc audit . --output json            # JSON envelope for agents (--json works too)
  anc audit --command rg               # audit a PATH-resolved binary by name
  anc emit coverage-matrix             # emit the spec coverage matrix
  anc emit schema                      # print the scorecard JSON Schema
  anc skill install claude_code          # install the bundle into Claude Code

When the first argument is not a subcommand, `audit` is inserted automatically:
  anc .                  ≡  anc audit .
  anc --command rg       ≡  anc audit --command rg

Exit codes of `anc audit`:
  0  clean   1  warnings only   2  failures or usage error   3  could not check

Bare `anc` (no arguments) prints this help and exits 2 — a deliberate guard
that prevents recursive self-invocation when agentnative audits itself.")
)]
#[derive(Debug)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Suppress non-essential output. Default: false (warnings and progress
    /// notes are written to stderr). Cannot be combined with `--verbose`, and
    /// overrides `AGENTNATIVE_VERBOSE`. `AGENTNATIVE_QUIET` turns it on for any
    /// value but `0`, `false`, `no`, `off`, or empty.
    #[arg(
        long,
        short = 'q',
        global = true,
        env = QUIET_ENV,
        value_parser = FalseyValueParser::new()
    )]
    pub quiet: bool,

    /// Escalate diagnostic detail. `-v` is shorthand for `--verbose`.
    /// Cannot be combined with `--quiet`, and overrides `AGENTNATIVE_QUIET`.
    /// `AGENTNATIVE_VERBOSE` turns it on for any value but `0`, `false`, `no`,
    /// `off`, or empty.
    #[arg(
        long,
        short = 'v',
        global = true,
        env = "AGENTNATIVE_VERBOSE",
        value_parser = FalseyValueParser::new(),
        conflicts_with = "quiet"
    )]
    pub verbose: bool,

    /// Print a curated examples block and exit. Pairs with `--output json`
    /// (or `--json`) so structured-output consumers can fetch the examples
    /// without parsing the full `--help` body.
    #[arg(long, global = true)]
    pub examples: bool,

    /// Emit JSON output. Short alias for `--output json` on subcommands that
    /// support it. Per the agent-native convention (`p2-should-json-aliases`),
    /// the short form works alongside the canonical `--output` enum.
    #[arg(long, global = true)]
    pub json: bool,

    /// Color control for text output. `auto` (default) emits ANSI styling
    /// when stdout is a terminal and `NO_COLOR` is unset. `always` forces
    /// styling on; `never` strips it. Honors the `NO_COLOR` environment
    /// variable in `auto` mode (<https://no-color.org/>).
    #[arg(
        long,
        global = true,
        value_name = "WHEN",
        default_value = "auto",
        env = "AGENTNATIVE_COLOR"
    )]
    pub color: ColorChoice,

    /// Strip section headers, evidence lines, summary line, and badge hint
    /// — emit only `id<TAB>status` per audit. Pipe-safe for grep, awk, and
    /// downstream tooling that wants the raw verdict stream without prose.
    /// Ignored in `--output json` mode.
    #[arg(long, global = true)]
    pub raw: bool,
}

/// `--color auto|always|never` — choice of when to emit ANSI styling.
/// Aligns with the cargo / rustc convention. `auto` consults TTY detection
/// and `NO_COLOR` at output time; the choice itself stays inert until
/// `format_text` queries `should_color()`.
#[derive(Clone, Copy, Debug, ValueEnum, Default, PartialEq, Eq)]
#[value(rename_all = "kebab-case")]
pub enum ColorChoice {
    #[default]
    Auto,
    Always,
    Never,
}

/// `--repo` accepts only a directory that exists.
fn existing_dir(value: &str) -> Result<std::path::PathBuf, String> {
    let path = std::path::PathBuf::from(value);
    if path.is_dir() {
        Ok(path)
    } else if path.exists() {
        Err("not a directory; pass the directory that holds the repo's `.anc.toml`".into())
    } else {
        Err("no such directory; pass the directory that holds the repo's `.anc.toml`".into())
    }
}

impl Cli {
    /// Parse `argv`, where an explicit `--verbose` or `--quiet` overrides what only
    /// the other's variable set. clap counts an environment value as given and
    /// refuses the pair, so for that case the other flag loses its variable.
    pub fn parse_argv(argv: &[OsString]) -> Result<Self, clap::Error> {
        let mut command = Self::command();
        let overridden = match (asks_verbose(argv), asks_quiet(argv)) {
            (true, false) => Some("quiet"),
            (false, true) => Some("verbose"),
            _ => None,
        };
        if let Some(flag) = overridden {
            command = command.mut_arg(flag, |arg| arg.env(Resettable::Reset));
        }
        let mut matches = command.try_get_matches_from_mut(argv)?;
        Self::from_arg_matches_mut(&mut matches).map_err(|e| e.format(&mut command))
    }
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Audit a CLI project or binary for agent-readiness
    ///
    /// Reads the target's manifests and workspace declarations (Cargo, npm,
    /// yarn, pnpm, Go, uv), the languages present, and the built binary to
    /// grade. Stdin is not consumed.
    /// Pass the target as a positional argument or via `--command <name>`
    /// to resolve from PATH. `-` is reserved and behaves like any other
    /// path argument (no special stdin meaning).
    #[command(after_help = concat!("Examples:
  anc audit .                                  # default: project at cwd
  anc audit . --output json                    # JSON envelope for agents
  anc audit . --output json --principle 2      # filter to P2 (Structured Output)
  anc audit --command rg                       # PATH-resolved binary
  anc audit ./target/release/anc --binary      # behavioral audits only
  anc audit --command xr --repo ./xr-src       # .anc.toml from a repo you fetched
  anc audit . --bin xr                         # one of several built binaries

Defaults: path = `.`, output = text, no principle filter.

Config: anc applies every `.anc.toml` from the target's repository root down to the target, over `~/.anc.toml`. A binary is located by its real file, symlinks resolved. AGENTNATIVE_HOME_CONFIG relocates `~/.anc.toml`. Where anc looks, merging, and the hint: https://github.com/brettdavies/agentnative-cli#configuration-anctoml

", crate::exit_table!(), "

A missing path, a command not on PATH, or a non-executable file also exits 2."))]
    Audit {
        /// Path to project directory or binary
        #[arg(default_value = ".")]
        path: std::path::PathBuf,

        /// Resolve a command from PATH and run behavioral audits against it
        #[arg(
            long,
            value_name = "NAME",
            value_hint = ValueHint::CommandName,
            conflicts_with = "path",
            conflicts_with = "source",
        )]
        command: Option<String>,

        /// Run only behavioral audits (skip source analysis). To choose
        /// which binary a directory grades, use --bin
        #[arg(long)]
        binary: bool,

        /// Grade this binary when the directory builds several: a bin name,
        /// or the path anc prints for it. Unrelated to --binary, which runs
        /// only behavioral audits
        #[arg(
            long,
            value_name = "NAME",
            env = "AGENTNATIVE_BIN",
            conflicts_with = "command"
        )]
        bin: Option<String>,

        /// Read `.anc.toml` from this directory instead of the target's
        /// repository. For a repo you fetched for a tool installed elsewhere:
        /// anc reads `<PATH>/.anc.toml` over `~/.anc.toml` and never fetches.
        #[arg(
            long,
            value_name = "PATH",
            env = "AGENTNATIVE_REPO",
            value_hint = ValueHint::DirPath,
            value_parser = existing_dir,
        )]
        repo: Option<std::path::PathBuf>,

        /// Run only source audits (skip behavioral)
        #[arg(long)]
        source: bool,

        /// Filter audits by principle number (1-8)
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=8))]
        principle: Option<u8>,

        /// Output format
        #[arg(long, default_value = "text")]
        output: OutputFormat,

        /// Include test code in source analysis
        #[arg(long)]
        include_tests: bool,

        /// Threads that read source files for source analysis, at least 1.
        /// Default: one per available core, capped to bound memory, and never
        /// more than the files read
        #[arg(
            long,
            value_name = "N",
            env = "AGENTNATIVE_JOBS",
            value_parser = clap::value_parser!(u16).range(1..),
        )]
        jobs: Option<u16>,

        /// Exemption category for the target. Suppresses audits that do not
        /// apply to this class of tool — e.g., TUI apps legitimately
        /// intercept the TTY, so `--audit-profile human-tui` skips the
        /// interactive-prompt MUSTs. Suppressed audits emit `Skip` with
        /// structured evidence so readers see what was excluded.
        #[arg(long, value_name = "CATEGORY")]
        audit_profile: Option<AuditProfile>,
    },
    #[cfg(feature = "web")]
    /// Audit a website for agent-readiness
    ///
    /// Runs the anc.dev web-audit registry against a target from this
    /// machine, so a localhost, private or internal site the hosted auditor
    /// cannot reach is auditable where it runs. Every probe is issued from
    /// here. Besides the target, it contacts the target's `www.` or bare
    /// sibling, with one request that reads only the status and only when
    /// the sibling resolves to the target's address class; the hosts the
    /// target declares (an MCP endpoint a server card names, wire-probed
    /// only after that host publishes a document naming it; an API host the
    /// api-catalog anchors), within the host, request, and time limits the
    /// site publishes, unless `--no-follow` is set; and the public DNS
    /// resolvers the `dns-aid` check queries, which are withheld for a
    /// target not known to be public unless `--external-dns` is set, and for any
    /// target with `--no-external-dns`.
    ///
    /// For a public target a run also reads
    /// `https://anc.dev/api/web-audit/version`, to say when this build's
    /// web-audit contract differs from the one anc.dev serves. A local or
    /// private target's run never contacts anc.dev, `--no-external-dns`
    /// withholds the read, and `--no-follow` does not. A failed read prints no
    /// note, and `--verbose` says why. A difference prints a `Note:` in a text
    /// report; with `--output json` or `--check` it prints
    /// `warning: contract-differs: ...` on stderr, and `--verbose` prints
    /// `verbose: anc.dev contract: ...` there. A `--quiet` run sends no read, so
    /// it never says the contracts differ, and it changes no row.
    ///
    /// An MCP endpoint that requires sign-in reports its session and
    /// handshake rows `n_a` (`auth-required`) unless the run presents a
    /// bearer token for it. A token is sent only when its own channel names
    /// the URL host it belongs to, a hostname with an optional port. Set the
    /// two for the one invocation, rather than exporting them:
    /// `ANC_WEB_TOKEN=<token> ANC_WEB_TOKEN_HOST=<host> anc web <target>`, or
    /// pipe it in: `--token-stdin --token-host <host>`. `--token-host` does not
    /// bind `ANC_WEB_TOKEN`, because an audited site can suggest that flag;
    /// given beside `ANC_WEB_TOKEN_HOST`, it must name the same host. The token
    /// goes only to the audited MCP endpoint's handshake and session requests,
    /// and only when the endpoint of record is on exactly that host: the
    /// audited site's own endpoint, or, when the site has none, one it declares
    /// on a host that confirms it. It never goes to any other host, a metadata
    /// document, a sign-in server, or the request that checks a token-less
    /// client is refused. Otherwise the token is not sent: the run prints
    /// `warning: token-not-sent: <message>` on stderr and continues without it.
    /// It is never printed, and every process anc starts runs without
    /// `ANC_WEB_TOKEN` or `ANC_WEB_TOKEN_HOST`. Only a run that names `web`
    /// reads `ANC_WEB_TOKEN`: a bare `anc <target>` can be a typo, so it sends
    /// no token and, when the target answers, says so on stderr.
    ///
    /// Each run reports two scores: relative scores the site relative to
    /// the checks that apply to this site; global measures it against a
    /// maximally agent-ready site.
    #[command(after_help = concat!("Examples:
  anc web localhost:8787                       # a local dev server, over https like any target
  anc web https://anc.dev                      # a public site
  anc web staging.internal:8080 --verbose      # list every passing row too
  anc web anc.dev --output json                # the scorecard on stdout, nothing else
  anc web anc.dev --check llms-txt             # gate a script on one check
  anc web anc.dev --site-type api              # score only the checks an API answers for
  anc web anc.dev --no-follow                  # the site alone, no host it declares
  anc web intranet.test --ca-cert ca.pem       # also trust a private CA's root
  anc web mcp.example.com --token-host mcp.example.com --token-stdin < token
                                               # sign in to the MCP endpoint there
  anc emit web-checks                          # every check id, offline
  anc emit web-remediation                     # the whole fix catalog, offline

When the first argument looks like a network target, `web` is inserted
automatically:
  anc anc.dev        ≡  anc web anc.dev
  anc localhost:8787 ≡  anc web localhost:8787
", routing_rule!(), "

", crate::exit_table!(), "

A check fails on a MUST miss and warns on a SHOULD or MAY miss.
A target that is invalid, not https, unreachable, or serving an untrusted
certificate also exits 3, and so does a check the deadline cut short."))]
    Web {
        /// Target URL or host. A scheme-less target defaults to https,
        /// localhost included: every run sends HTTPS only, and an http://
        /// target ends unreachable before any request goes out.
        #[arg(value_hint = ValueHint::Url)]
        target: String,

        /// Score only the checks that apply to this kind of site. Omitted,
        /// every check applies, matching the hosted auditor's default.
        #[arg(long, value_name = "KIND")]
        site_type: Option<SiteType>,

        /// Report one check by id and exit with that row's code. Run
        /// `anc emit web-checks` for the full list of ids.
        #[arg(long, value_name = "ID")]
        check: Option<String>,

        /// Let the DNS-over-HTTPS checks query public resolvers even when
        /// the target is not known to be public. Without it those rows report
        /// `n_a` rather than sending the target's hostname to a third
        /// party. It and `--no-external-dns` override each other, and the
        /// last one wins.
        #[arg(long, overrides_with = "no_external_dns")]
        external_dns: bool,

        /// Withhold the DNS-over-HTTPS checks for any target, so anc sends the
        /// target's hostname to no public DNS-over-HTTPS resolver. Those rows
        /// report `n_a`. The system resolver still looks the name up to connect.
        /// It also withholds the anc.dev contract read. Use it for an internal
        /// host on a routable address, which reads as public. It and
        /// `--external-dns` override each other, and the last one wins.
        #[arg(long, overrides_with = "external_dns")]
        no_external_dns: bool,

        /// Leave unrequested every host the target's discovery documents
        /// declare. Rows that depend on a declared host report `n_a`
        /// (`follow-disabled`), and the scorecard records
        /// `follow_declarations: false`. The target's `www.` or bare
        /// sibling is still asked for its root, and the two still audit as
        /// one site when one redirects to the other and the sibling
        /// resolves to the target's address class.
        #[arg(long)]
        no_follow: bool,

        /// Also trust the root certificates in this PEM file, for any
        /// target. Repeat for several files. A local or private target
        /// already trusts the OS trust store; a public target trusts the
        /// bundled Mozilla roots. Chain and hostname checks always run.
        #[arg(long = "ca-cert", value_name = "FILE", value_hint = ValueHint::FilePath)]
        ca_cert: Vec<std::path::PathBuf>,

        /// Read a bearer token for the audited MCP endpoint from the first
        /// line of stdin, in place of `ANC_WEB_TOKEN`. The token goes only
        /// to that endpoint's handshake and session requests, and only when
        /// `--token-host` names its host.
        #[arg(long)]
        token_stdin: bool,

        /// The URL host a token on stdin belongs to: a hostname with an optional
        /// port, such as `mcp.example.com` or `localhost:8787`, with no scheme,
        /// path, query, or userinfo. No port means 443. The token goes only to
        /// an MCP endpoint of record on exactly this host, and a declared host
        /// has to confirm the endpoint first. It does not bind `ANC_WEB_TOKEN`,
        /// which `ANC_WEB_TOKEN_HOST` binds; given beside that variable, it must
        /// name the same host.
        #[arg(long, value_name = "HOST", display_order = 6)]
        token_host: Option<String>,

        /// Output format
        #[arg(long, default_value = "text")]
        output: OutputFormat,
    },
    /// Generate shell completions
    Completions {
        /// Shell to generate for
        shell: Shell,
    },
    /// Render build artifacts (coverage matrix, scorecard schema)
    #[cfg_attr(
        feature = "web",
        command(after_help = "Examples:
  anc emit coverage-matrix                            # write docs/coverage-matrix.md + coverage/matrix.json
  anc emit coverage-matrix --check                    # CI drift guard (non-zero on mismatch)
  anc emit coverage-matrix --out /tmp/cov.md          # custom output path
  anc emit schema                                     # print the scorecard JSON Schema to stdout
  anc emit schema | jq '.title'                       # pipe into jq for inspection
  anc emit web-checks | jq -r '.checks[].id'          # every `anc web --check` id
  anc emit web-schema                                 # the web-scorecard JSON Schema
  anc emit web-remediation                            # the web-audit fix catalog")
    )]
    #[cfg_attr(
        not(feature = "web"),
        command(after_help = "Examples:
  anc emit coverage-matrix                            # write docs/coverage-matrix.md + coverage/matrix.json
  anc emit coverage-matrix --check                    # CI drift guard (non-zero on mismatch)
  anc emit coverage-matrix --out /tmp/cov.md          # custom output path
  anc emit schema                                     # print the scorecard JSON Schema to stdout
  anc emit schema | jq '.title'                       # pipe into jq for inspection")
    )]
    Emit {
        #[command(subcommand)]
        artifact: EmitKind,
    },
    /// Install or manage the agentnative skill bundle
    ///
    /// Namespace for bundle operations. `anc skill install <host>` downloads
    /// the hosted skill package from anc.dev, checks its SHA-256, and
    /// installs it into a host's canonical skills directory; `anc skill
    /// update <host>` replaces an existing install with the current package.
    #[command(after_help = "Examples:
  anc skill install claude_code                # install bundle to Claude Code
  anc skill install claude_code --dry-run      # read the record, print the install command
  anc skill install --all                      # install across every known host
  anc skill update claude_code                 # refresh an existing install
  anc skill install codex --output json        # JSON envelope for agent consumption")]
    Skill {
        #[command(subcommand)]
        cmd: SkillCmd,
    },
}

#[derive(Debug, Subcommand)]
pub enum SkillCmd {
    /// Install the skill bundle into a host's canonical skills directory.
    ///
    /// Needs `curl` on PATH. If the site adds a host before this `anc`
    /// release knows about it, or `curl` is not available, install by hand:
    /// `https://anc.dev/skill` gives a download, a SHA-256 check, and an
    /// extraction for any destination.
    Install {
        /// Target host. Required unless `--all` is set.
        host: Option<SkillHost>,

        /// Install into every known host in one invocation.
        #[arg(long, conflicts_with = "host")]
        all: bool,

        /// Read the package record, check that the install could write where
        /// it goes, and print the install command, writing nothing. Captures
        /// cleanly via `eval $(anc skill install --dry-run <host>)`.
        #[arg(long)]
        dry_run: bool,

        /// Output format for the result envelope.
        #[arg(long, default_value = "text")]
        output: OutputFormat,
    },
    /// Refresh an installed skill bundle to the latest published version.
    ///
    /// An update replaces the install directory, so local edits there are
    /// lost. A host with no install gets a fresh one.
    Update {
        /// Target host. Required unless `--all` is set.
        host: Option<SkillHost>,

        /// Refresh every known host in one invocation.
        #[arg(long, conflicts_with = "host")]
        all: bool,

        /// Read the package record, check that the update could write where it
        /// goes, and print the update command, writing nothing.
        #[arg(long)]
        dry_run: bool,

        /// Output format for the result envelope.
        #[arg(long, default_value = "text")]
        output: OutputFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum EmitKind {
    /// Render the spec coverage matrix (registry → audits → artifact).
    CoverageMatrix {
        /// Path for the Markdown artifact. Defaults to `docs/coverage-matrix.md`.
        #[arg(long, value_name = "PATH", default_value = "docs/coverage-matrix.md")]
        out: std::path::PathBuf,

        /// Path for the JSON artifact. Defaults to `coverage/matrix.json`.
        #[arg(
            long = "json-out",
            value_name = "PATH",
            default_value = "coverage/matrix.json"
        )]
        json_out: std::path::PathBuf,

        /// Exit non-zero when committed artifacts differ from rendered output. CI drift guard.
        #[arg(long)]
        check: bool,
    },
    /// Print the scorecard JSON Schema (draft 2020-12) to stdout.
    ///
    /// Consumers (site renderer, leaderboards, agent integrations) validate
    /// scorecards against this contract instead of inferring shape from
    /// sample output. The schema is the same document committed at
    /// `schema/scorecard.schema.json` in this repo.
    Schema,
    #[cfg(feature = "web")]
    /// Print the compiled web-audit check registry as JSON.
    ///
    /// Every id `anc web --check <id>` accepts, with the label, category,
    /// tier, keyword, principle, site types and hint the run scores it
    /// against. Compiled into the binary from the vendored anc.dev
    /// registry, so it needs no network.
    WebChecks,
    #[cfg(feature = "web")]
    /// Print the web-scorecard JSON Schema (draft 2020-12) to stdout.
    ///
    /// The contract `anc web --output json` emits, which is the same
    /// document the hosted auditor's scorecards validate against.
    WebSchema,
    #[cfg(feature = "web")]
    /// Print the web-audit fix catalog as JSON.
    ///
    /// One entry per check: the goal, the markdown fix and its doc links,
    /// the same text `anc web` prints under a failing row. Compiled in, so
    /// an agent can read the whole catalog offline.
    WebRemediation,
}

#[cfg(feature = "web")]
/// `--site-type content|api` — which family of checks applies. Mirrors the
/// hosted auditor's caller-supplied `site_type`, which is never detected:
/// omitting it applies every check.
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
#[value(rename_all = "kebab-case")]
pub enum SiteType {
    /// A documentation or content site.
    Content,
    /// An API.
    Api,
}

#[cfg(feature = "web")]
impl From<SiteType> for crate::web_audit::scorecard::DeclaredSiteType {
    fn from(t: SiteType) -> Self {
        match t {
            SiteType::Content => crate::web_audit::scorecard::DeclaredSiteType::Content,
            SiteType::Api => crate::web_audit::scorecard::DeclaredSiteType::Api,
        }
    }
}

#[derive(Debug, Clone, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
}

/// Exemption category for `--audit-profile`. Mirrors
/// `ExceptionCategory` in the registry one-to-one; the `From` impl below
/// converts between them at the call site. Kept as a CLI-owned type so
/// clap controls the surface (`value_enum` validation, shell completions)
/// without leaking clap into the registry module.
#[derive(Clone, Copy, ValueEnum, PartialEq, Eq, Debug)]
#[value(rename_all = "kebab-case")]
pub enum AuditProfile {
    /// TUI-by-design tools (lazygit, k9s, btop). Suppresses
    /// interactive-prompt MUSTs and SIGPIPE — their contract is the TTY.
    HumanTui,
    /// File-traversal utilities (fd, find). Reserved for subcommand-structure
    /// relaxations as those audits land.
    FileTraversal,
    /// POSIX utilities (cat, sed, awk). P1 interactive-prompt MUSTs
    /// satisfied vacuously via stdin-primary input.
    PosixUtility,
    /// Diagnostic tools (nvidia-smi, vmstat). No write operations, so the
    /// P5 mutation-boundary MUSTs do not apply.
    DiagnosticOnly,
}

impl From<AuditProfile> for ExceptionCategory {
    fn from(p: AuditProfile) -> Self {
        match p {
            AuditProfile::HumanTui => ExceptionCategory::HumanTui,
            AuditProfile::FileTraversal => ExceptionCategory::FileTraversal,
            AuditProfile::PosixUtility => ExceptionCategory::PosixUtility,
            AuditProfile::DiagnosticOnly => ExceptionCategory::DiagnosticOnly,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::principles::registry::ALL_EXCEPTION_CATEGORIES;
    use clap::ValueEnum;

    #[cfg(feature = "web")]
    fn external_dns_flags(args: &[&str]) -> (bool, bool) {
        let argv = ["anc", "web", "anc.dev"].iter().chain(args);
        match Cli::try_parse_from(argv)
            .expect("a valid invocation")
            .command
        {
            Some(Commands::Web {
                external_dns,
                no_external_dns,
                ..
            }) => (external_dns, no_external_dns),
            _ => panic!("expected the web subcommand"),
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn the_last_external_dns_flag_wins() {
        assert_eq!(external_dns_flags(&[]), (false, false));
        assert_eq!(external_dns_flags(&["--external-dns"]), (true, false));
        assert_eq!(external_dns_flags(&["--no-external-dns"]), (false, true));
        assert_eq!(
            external_dns_flags(&["--external-dns", "--no-external-dns"]),
            (false, true)
        );
        assert_eq!(
            external_dns_flags(&["--no-external-dns", "--external-dns"]),
            (true, false)
        );
    }

    /// Every CLI `AuditProfile` variant must map to a distinct
    /// `ExceptionCategory`, and every `ExceptionCategory` must be
    /// reachable from at least one `AuditProfile` variant. Failing this
    /// test means adding a category on one side without the other —
    /// either the CLI accepts a profile that suppresses nothing, or the
    /// registry defines a category no CLI user can reach.
    #[test]
    fn audit_profile_and_exception_category_variants_are_isomorphic() {
        let cli_mapped: std::collections::HashSet<&'static str> = AuditProfile::value_variants()
            .iter()
            .map(|v| ExceptionCategory::from(*v).as_kebab_case())
            .collect();
        let registry_kebab: std::collections::HashSet<&'static str> = ALL_EXCEPTION_CATEGORIES
            .iter()
            .map(|c| c.as_kebab_case())
            .collect();

        assert_eq!(
            cli_mapped, registry_kebab,
            "AuditProfile (cli) and ExceptionCategory (registry) variants must be isomorphic. \
             CLI-reachable: {cli_mapped:?}, registry: {registry_kebab:?}",
        );
    }

    /// The kebab-case string clap renders for each `AuditProfile` variant
    /// must equal the kebab-case the registry emits — otherwise the flag
    /// value a user types on the CLI won't match the `audit_profile` field
    /// echoed in JSON output.
    #[test]
    fn audit_profile_clap_name_matches_registry_kebab_case() {
        for variant in AuditProfile::value_variants() {
            let clap_name = variant
                .to_possible_value()
                .expect("AuditProfile variants have clap names")
                .get_name()
                .to_string();
            let registry_name = ExceptionCategory::from(*variant).as_kebab_case();
            assert_eq!(
                clap_name, registry_name,
                "clap value name and registry kebab-case must match for every variant",
            );
        }
    }

    #[test]
    fn audit_help_links_the_config_docs() {
        let cli = <Cli as clap::CommandFactory>::command();
        let audit = cli.find_subcommand("audit").expect("audit subcommand");
        let help = audit
            .get_after_help()
            .expect("audit after_help")
            .to_string();
        assert!(
            help.contains(crate::anc_toml::DOCS_URL),
            "audit help: {help}"
        );
    }
}
