//! A run that ends without a scorecard: the reason, the hints, the next
//! step, and the exit code it returns.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::exit::{EXIT_COULD_NOT_CHECK, EXIT_FAILURES};
use crate::argv::format_invocation;
use crate::json_error::NextStep;
use crate::spawn_env::WEB_TOKEN_ENV;
use crate::web_audit::audit_resolver::{OUTSIDE_ITS_CLASS, RESOLVED_TO_METADATA};
use crate::web_audit::credential::{TokenError, TokenSource};
use crate::web_audit::fetch::trust::CaCertError;
use crate::web_audit::locality::{Locality, METADATA_ENDPOINT, classify_literal};
use crate::web_audit::registry::RETIRED_CHECKS;

/// A run that ended without a scorecard, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The stable, kebab-case reason an agent branches on.
    pub slug: &'static str,
    /// What went wrong, in one sentence.
    pub message: String,
    /// The cause and what to try, one line each.
    pub hints: Vec<String>,
    /// The action, command and docs an agent takes next.
    pub next_step: NextStep,
    /// The exit code this failure returns.
    pub exit_code: i32,
    /// The input the failure names, spelled as clap's own errors spell it:
    /// `<TARGET>`, `--check <ID>` or `--ca-cert <FILE>`.
    pub argument: &'static str,
    /// The value of [`Failure::argument`] the failure is about.
    pub value: String,
    /// The check that replaced a retired `--check` id.
    pub successor: Option<&'static str>,
}

/// The positional `anc web` audits, as clap names it.
const TARGET_ARGUMENT: &str = "<TARGET>";
/// The `--check` flag, as clap names it.
const CHECK_ARGUMENT: &str = "--check <ID>";
/// The `--ca-cert` flag, as clap names it.
const CA_CERT_ARGUMENT: &str = "--ca-cert <FILE>";
/// The `--token-stdin` flag, as clap names it.
const TOKEN_STDIN_ARGUMENT: &str = "--token-stdin";

/// `anc web` with `args`, shell-quoted so the line runs as printed.
fn web_command(args: &[&str]) -> String {
    let argv: Vec<OsString> = ["anc", "web"]
        .iter()
        .chain(args)
        .map(OsString::from)
        .collect();
    format_invocation(&argv)
}

/// `anc web` with the same target and roots.
fn web_argv(token: &str, ca_cert: &[PathBuf]) -> Vec<OsString> {
    let mut argv: Vec<OsString> = vec!["anc".into(), "web".into(), token.into()];
    for path in ca_cert {
        argv.push("--ca-cert".into());
        argv.push(path.into());
    }
    argv
}

/// The same target and roots with `--verbose`, runnable once the server is fixed.
fn rerun_verbosely(token: &str, ca_cert: &[PathBuf]) -> String {
    let mut argv = web_argv(token, ca_cert);
    argv.push("--verbose".into());
    format_invocation(&argv)
}

/// The target gave the audit nothing to read. The engine's reason is the hosted
/// auditor's wording, which speaks for its own vantage point, so the local run says
/// what is true here instead: nothing on this machine's network path answered, or,
/// with `tls_error`, a server answered and failed the TLS handshake. When the
/// target's `www.` or bare sibling answered, the sibling is the host to audit.
pub fn unreachable_failure(
    token: &str,
    normalized: &str,
    defaulted_https: bool,
    sibling: Option<&str>,
    ca_cert: &[PathBuf],
    tls_error: Option<&str>,
) -> Failure {
    let mut hints = vec![match tls_error {
        Some(_) => format!(
            "{normalized} answered without completing a TLS handshake; anc web sends no \
             plaintext request, so a server speaking plain HTTP on that port cannot be \
             audited until it serves TLS"
        ),
        None => format!(
            "no HTTP response from {normalized}, on the root fetch or on any MCP discovery probe"
        ),
    }];
    if defaulted_https && tls_error.is_none() {
        hints.push(
            "the scheme defaulted to https; anc web sends no plaintext request, so a server \
             that speaks only HTTP cannot be audited until it serves TLS"
                .to_string(),
        );
    }
    let said = match tls_error {
        Some(error) => format!("{normalized} did not complete a TLS handshake: {error}"),
        None => format!("{normalized} did not answer any probe"),
    };
    let (message, next_step) = match sibling {
        Some(host) => {
            hints.push(format!(
                "{host}, its www. or bare sibling, answered: audit that host instead"
            ));
            (
                format!("{said}; {host} answered"),
                NextStep::fix_target(format_invocation(&web_argv(host, ca_cert))),
            )
        }
        None => {
            if tls_error.is_none() {
                hints.push(
                    "check that the server is running and that this machine can reach it"
                        .to_string(),
                );
            }
            (said, NextStep::retry(rerun_verbosely(token, ca_cert)))
        }
    };
    Failure {
        slug: "target-unreachable",
        message,
        hints,
        next_step,
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: normalized.to_string(),
        successor: None,
    }
}

/// The target answered with a certificate chain no root in the trust set
/// vouches for. Nothing was sent past the handshake, and retrying changes
/// nothing; trusting the server's CA does.
pub fn untrusted_certificate_failure(
    token: &str,
    normalized: &str,
    evidence: &str,
    ca_cert: &[PathBuf],
) -> Failure {
    Failure {
        slug: "untrusted-certificate",
        message: format!(
            "{normalized} presented a certificate chain this run does not trust: {evidence}"
        ),
        hints: vec![
            "if the server's certificate comes from a private or development CA, pass that \
             CA's PEM certificate with `--ca-cert <FILE>`, or install it in the OS trust store, \
             which a local or private target also trusts"
                .to_string(),
            "a `--ca-cert` file that names the right CA may be out of date: a regenerated \
             development CA keeps its name and changes its key, so pass its current certificate"
                .to_string(),
        ],
        next_step: NextStep::add_ca_cert(format!(
            "{} --ca-cert <FILE>",
            format_invocation(&web_argv(token, ca_cert))
        )),
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: normalized.to_string(),
        successor: None,
    }
}

/// A certificate on the way to the target fails a check no root waives. Nothing
/// was sent past the handshake, and trusting another CA changes nothing. The
/// certificate can be the redirect's, since a redirect's failure reads as the root
/// fetch's, and the message carries the evidence because JSON mode prints no hints.
pub fn invalid_certificate_failure(
    token: &str,
    normalized: &str,
    evidence: &str,
    ca_cert: &[PathBuf],
    sibling: Option<&str>,
) -> Failure {
    let mut message = format!(
        "{normalized} or a redirect from it presented a certificate anc web rejects: {evidence}"
    );
    let mut hints = vec![
        "`--ca-cert` adds a root and waives no other check: the certificate has to name the \
         host you audit, be within its dates by this machine's clock, and be a leaf \
         (`CA:FALSE`), which `openssl req -x509` makes only when asked"
            .to_string(),
    ];
    if let Some(host) = sibling {
        message.push_str(&format!("; {host} answered"));
        hints.push(format!(
            "{host}, its www. or bare sibling, answered: audit that host instead"
        ));
    }
    Failure {
        slug: "invalid-certificate",
        message,
        hints,
        next_step: NextStep::retry(rerun_verbosely(token, ca_cert)),
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: normalized.to_string(),
        successor: None,
    }
}

/// The target is `http`, or its root redirects to `http`: the run ends
/// before any plaintext request, with the engine's no-plaintext reason as
/// the message.
pub fn insecure_scheme_failure(normalized: &str, reason: &str, redirected: bool) -> Failure {
    let cause = if redirected {
        "the root redirects https to http; serve the site over https end to end"
    } else {
        "anc web sends HTTPS only, local targets included: serve the site over TLS and audit \
         its https URL"
    };
    Failure {
        slug: "insecure-scheme",
        message: reason.to_string(),
        hints: vec![
            cause.to_string(),
            "a certificate from a private or development CA needs `--ca-cert <FILE>`, or that \
             CA in the OS trust store"
                .to_string(),
        ],
        next_step: NextStep::fix_target(web_command(&["--help"])),
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: normalized.to_string(),
        successor: None,
    }
}

/// A `--ca-cert` file supplies no usable root, a usage error raised before
/// any request goes out.
pub fn ca_cert_failure(path: &Path, reason: &CaCertError) -> Failure {
    let shown = path.display().to_string();
    Failure {
        slug: "invalid-ca-cert",
        message: format!("cannot trust --ca-cert {shown}: {reason}"),
        hints: vec![
            "pass a PEM file holding the CA's root certificate, a block that begins \
             `-----BEGIN CERTIFICATE-----`"
                .to_string(),
        ],
        next_step: NextStep::show_help(web_command(&["--help"])),
        exit_code: EXIT_FAILURES,
        argument: CA_CERT_ARGUMENT,
        value: shown,
        successor: None,
    }
}

/// Why the root fetch was refused, when the target's name is classed by its shape
/// and answered with an address of another class. Trying again changes nothing; a
/// target named by an address, or by a name whose answer matches, does.
pub fn answer_outside_its_class(root_error: &str) -> Option<&str> {
    let reason = root_error.strip_prefix("blocked: ")?;
    reason.contains(OUTSIDE_ITS_CLASS).then_some(reason)
}

/// The target could not be read as an http(s) URL at all.
pub fn invalid_target_failure(token: &str, reason: &str) -> Failure {
    Failure {
        slug: "invalid-target",
        message: format!("cannot audit {token}: {reason}"),
        hints: vec![
            "pass a URL or a host, such as `anc web localhost:8787` or `anc web https://anc.dev`"
                .to_string(),
        ],
        next_step: NextStep::fix_target(web_command(&["--help"])),
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: token.to_string(),
        successor: None,
    }
}

/// The reason the root fetch was refused, when the target is a cloud metadata
/// endpoint: by shape, by what its name resolved to during classification, or by
/// what a name classed by its shape resolved to at connect. Trying again changes
/// none of them.
pub fn metadata_target_refusal<'a>(normalized: &str, root_error: &'a str) -> Option<&'a str> {
    let host = url::Url::parse(normalized).ok();
    let host = host
        .as_ref()
        .and_then(url::Url::host_str)
        .unwrap_or_default();
    if let Some(at_connect) = root_error.strip_prefix("NetworkError: ") {
        let own = at_connect.strip_prefix(host)?.strip_prefix(' ')? == RESOLVED_TO_METADATA;
        return own.then_some(at_connect);
    }
    let reason = root_error.strip_prefix("blocked: ")?;
    let by_shape = classify_literal(host).is_ok_and(|class| class == Some(Locality::Metadata));
    (by_shape || reason.ends_with(METADATA_ENDPOINT)).then_some(reason)
}

/// A target that is a cloud metadata endpoint: anc web never requests one.
pub fn metadata_target_failure(token: &str, reason: &str) -> Failure {
    refused_target_failure(
        token,
        reason,
        "audit the site's own host: anc web never requests a cloud metadata address",
    )
}

/// A target named by a `localhost`, `.internal` or single-label name that resolved
/// to an address outside the class its name gives it.
pub fn outside_its_class_failure(token: &str, reason: &str) -> Failure {
    refused_target_failure(
        token,
        reason,
        "a `localhost`, `.internal` or single-label name is local by its name, so every \
         address it resolves to has to be local too",
    )
}

fn refused_target_failure(token: &str, reason: &str, hint: &str) -> Failure {
    Failure {
        hints: vec![hint.to_string()],
        ..invalid_target_failure(token, reason)
    }
}

/// `--check` named an id the compiled registry does not carry, which is a
/// usage error rather than an unreachable surface. A retired id's failure
/// names the check that replaced it.
pub fn unknown_check_failure(id: &str) -> Failure {
    let successor = RETIRED_CHECKS
        .iter()
        .find(|(retired, _)| *retired == id)
        .map(|(_, successor)| *successor);
    let message = match successor {
        Some(successor) => format!("{id} is retired; its successor is {successor}"),
        None => format!("no such check: {id}"),
    };
    Failure {
        slug: "unknown-check",
        message,
        hints: vec!["run `anc emit web-checks` for every id this build scores".to_string()],
        next_step: NextStep::list_checks("anc emit web-checks".to_string()),
        exit_code: EXIT_FAILURES,
        argument: CHECK_ARGUMENT,
        value: id.to_string(),
        successor,
    }
}

/// No usable token was read, a usage error raised before any request
/// goes out. The value is never echoed: `value` is empty for an empty
/// token and `[redacted]` for one that was read.
pub fn token_failure(error: &TokenError) -> Failure {
    let (argument, source) = match error {
        TokenError::Empty(TokenSource::Env) | TokenError::Invalid(TokenSource::Env) => {
            (WEB_TOKEN_ENV, WEB_TOKEN_ENV)
        }
        _ => (TOKEN_STDIN_ARGUMENT, "stdin"),
    };
    let (slug, message, hint, value) = match error {
        TokenError::Empty(_) => (
            "empty-token",
            format!("the token from {source} is empty"),
            "pass the MCP endpoint's bearer token, or leave ANC_WEB_TOKEN unset to audit \
             without signing in",
            "",
        ),
        TokenError::Invalid(_) => (
            "invalid-token",
            format!("the token from {source} is not a bearer token"),
            "a bearer token is visible ASCII with no spaces; check that the whole token, \
             and nothing else, was passed",
            "[redacted]",
        ),
        TokenError::StdinTerminal => (
            "token-stdin-terminal",
            "--token-stdin reads the token from stdin, and stdin is a terminal".to_string(),
            "pipe the token in, for example `anc web <TARGET> --token-stdin < token.txt`",
            "",
        ),
        TokenError::StdinUnreadable(cause) => (
            "token-stdin-unreadable",
            format!("--token-stdin could not read stdin: {cause}"),
            "pipe the token in as one line of text",
            "",
        ),
    };
    Failure {
        slug,
        message,
        hints: vec![hint.to_string()],
        next_step: NextStep::show_help(web_command(&["--help"])),
        exit_code: EXIT_FAILURES,
        argument,
        value: value.to_string(),
        successor: None,
    }
}

impl Failure {
    /// The envelope's `kind`: `usage` for a failure that exits as a usage
    /// error, `runtime` for one that could not check.
    pub fn kind(&self) -> &'static str {
        if self.exit_code == EXIT_FAILURES {
            "usage"
        } else {
            "runtime"
        }
    }
}

/// The text rendering of a failure: the problem, then the cause and the
/// next thing to try, then the code and what earned it.
pub fn format_failure(failure: &Failure) -> String {
    let mut out = format!("error: {}\n", failure.message);
    for hint in &failure.hints {
        let _ = writeln!(out, "  {hint}");
    }
    if let Some(command) = &failure.next_step.command {
        let _ = writeln!(out, "  next: {command}");
    }
    let _ = writeln!(
        out,
        "\nexit {}: {}",
        failure.exit_code,
        failure_meaning(failure.exit_code)
    );
    out
}

/// What a failure's exit code means, as the exit table words it. A run
/// that ends without a scorecard exits 2 only for a usage error.
fn failure_meaning(exit_code: i32) -> &'static str {
    match exit_code {
        EXIT_FAILURES => "usage error",
        _ => "could not check",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_whose_answer_is_outside_its_class_is_refused_rather_than_retried() {
        let refused = "blocked: mcp is local by its name and resolved to a public address; \
                       name the host by an address, or by a name that resolves to local addresses only";
        let reason = answer_outside_its_class(refused).expect("a refusal");
        assert!(reason.starts_with("mcp is local by its name"), "{reason}");
        let failure = invalid_target_failure("mcp", reason);
        assert_eq!(failure.slug, "invalid-target");
        assert!(
            failure.message.contains("name the host by an address"),
            "{}",
            failure.message
        );
        for other in [
            "blocked: could not resolve down.example",
            "NetworkError: connection refused",
        ] {
            assert_eq!(answer_outside_its_class(other), None, "{other}");
        }
    }

    #[test]
    fn a_target_resolving_to_metadata_at_connect_is_refused_rather_than_retried() {
        let at_connect = "NetworkError: metadata resolved to a cloud metadata address";
        assert_eq!(
            metadata_target_refusal("https://metadata/", at_connect),
            Some("metadata resolved to a cloud metadata address")
        );
        // Another host's refusal on a redirect hop is not the target's.
        assert_eq!(
            metadata_target_refusal("https://example.com/", at_connect),
            None
        );
    }

    #[test]
    fn a_refused_target_says_why_rather_than_how_to_spell_one() {
        for failure in [
            metadata_target_failure(
                "169.254.169.254",
                "169.254.169.254 is a cloud metadata endpoint",
            ),
            outside_its_class_failure(
                "mcp",
                "mcp is local by its name and resolved to a public address; name the host by an \
                 address, or by a name that resolves to local addresses only",
            ),
        ] {
            assert_eq!(failure.slug, "invalid-target");
            assert_eq!(failure.exit_code, EXIT_COULD_NOT_CHECK);
            let text = format_failure(&failure);
            assert!(!text.contains("pass a URL or a host"), "{text}");
        }
    }

    #[test]
    fn a_refused_root_is_a_metadata_target_by_shape_or_by_what_its_name_resolved_to() {
        let by_shape = "blocked: ipv4 169.254.169.254 is in blocked range 169.254.0.0/16";
        assert_eq!(
            metadata_target_refusal("https://169.254.169.254/", by_shape),
            by_shape.strip_prefix("blocked: ")
        );
        let by_name = "blocked: rebind.example is a cloud metadata endpoint";
        assert_eq!(
            metadata_target_refusal("https://rebind.example/", by_name),
            by_name.strip_prefix("blocked: ")
        );
        for (target, other) in [
            (
                "https://down.example/",
                "blocked: could not resolve down.example",
            ),
            ("https://example.com/", "NetworkError: connection refused"),
        ] {
            assert_eq!(metadata_target_refusal(target, other), None, "{other}");
        }
    }

    #[test]
    fn a_retry_command_quotes_a_target_a_shell_would_split() {
        let failure = unreachable_failure(
            "http://127.0.0.1:9/?a=1&b=2",
            "http://127.0.0.1:9/?a=1&b=2",
            false,
            None,
            &[],
            None,
        );
        assert_eq!(
            failure.next_step.command.as_deref(),
            Some("anc web 'http://127.0.0.1:9/?a=1&b=2' --verbose")
        );
        let plain =
            unreachable_failure("127.0.0.1:9", "http://127.0.0.1:9/", false, None, &[], None);
        assert_eq!(
            plain.next_step.command.as_deref(),
            Some("anc web 127.0.0.1:9 --verbose")
        );
    }

    #[test]
    fn a_rejected_certificate_names_the_sibling_that_answered() {
        let evidence = "TlsError: certificate rejected (invalid peer certificate: \
                        certificate not valid for name \"example.com\")";
        let failure = invalid_certificate_failure(
            "example.com",
            "https://example.com/",
            evidence,
            &[],
            Some("www.example.com"),
        );
        assert!(
            failure.message.ends_with("; www.example.com answered"),
            "{}",
            failure.message
        );
        assert!(
            format_failure(&failure)
                .contains("www.example.com, its www. or bare sibling, answered"),
            "{failure:?}"
        );
        let alone =
            invalid_certificate_failure("example.com", "https://example.com/", evidence, &[], None);
        assert!(!alone.message.contains("answered"), "{}", alone.message);
    }

    #[test]
    fn a_failed_handshake_says_the_server_answered() {
        let failure = unreachable_failure(
            "https://127.0.0.1:9/",
            "https://127.0.0.1:9/",
            false,
            None,
            &[],
            Some("TlsError: received corrupt message"),
        );
        let text = format_failure(&failure);
        assert!(!text.contains("check that the server is running"), "{text}");
        assert!(!text.contains("no HTTP response"), "{text}");
        assert!(text.contains("plain HTTP"), "{text}");
    }

    #[test]
    fn an_untrusted_chain_carries_its_evidence_in_the_message() {
        let evidence = "TlsError: chain rejected by bundled roots and --ca-cert roots \
                        (invalid peer certificate: BadSignature)";
        let failure =
            untrusted_certificate_failure("example.com", "https://example.com/", evidence, &[]);
        assert!(failure.message.ends_with(evidence), "{}", failure.message);
        assert!(
            format_failure(&failure).contains("may be out of date"),
            "{failure:?}"
        );
    }

    #[test]
    fn an_unreachable_target_whose_sibling_answered_points_at_the_sibling() {
        let failure = unreachable_failure(
            "example.com",
            "https://example.com/",
            false,
            Some("www.example.com"),
            &[],
            None,
        );
        let json: serde_json::Value = serde_json::from_str(&crate::json_error::render_error_with(
            failure.kind(),
            failure.slug,
            &failure.message,
            failure.exit_code,
            &failure.next_step,
            serde_json::Map::new(),
        ))
        .unwrap();
        assert_eq!(json["error"], "target-unreachable");
        assert!(
            json["message"]
                .as_str()
                .is_some_and(|m| m.contains("www.example.com answered")),
            "{json}"
        );
        assert_eq!(json["next_step"]["action"], "fix-target", "{json}");
        assert_eq!(
            json["next_step"]["command"], "anc web www.example.com",
            "{json}"
        );

        let text = format_failure(&failure);
        assert!(text.contains("www.example.com answered"), "{text}");
        assert!(text.contains("  next: anc web www.example.com\n"), "{text}");

        // The sibling's command keeps the run's roots, and the message keeps what the
        // target itself did.
        let failed_handshake = unreachable_failure(
            "example.com",
            "https://example.com/",
            false,
            Some("www.example.com"),
            &[PathBuf::from("/tmp/ca.pem")],
            Some("TlsError: received corrupt message"),
        );
        assert_eq!(
            failed_handshake.next_step.command.as_deref(),
            Some("anc web www.example.com --ca-cert /tmp/ca.pem")
        );
        assert_eq!(
            failed_handshake.message,
            "https://example.com/ did not complete a TLS handshake: \
             TlsError: received corrupt message; www.example.com answered"
        );

        let alone = unreachable_failure(
            "example.com",
            "https://example.com/",
            false,
            None,
            &[],
            None,
        );
        assert_eq!(
            alone.next_step.command.as_deref(),
            Some("anc web example.com --verbose")
        );
        assert!(!format_failure(&alone).contains("answered"));
    }

    #[test]
    fn the_failure_trailer_names_what_its_exit_code_means() {
        let unknown = format_failure(&unknown_check_failure("no-such-check"));
        assert!(unknown.ends_with("\nexit 2: usage error\n"), "{unknown}");
        let unreachable = format_failure(&unreachable_failure(
            "127.0.0.1:9",
            "http://127.0.0.1:9/",
            false,
            None,
            &[],
            None,
        ));
        assert!(
            unreachable.ends_with("\nexit 3: could not check\n"),
            "{unreachable}"
        );
        let invalid = format_failure(&invalid_target_failure("ftp://x", "unsupported scheme"));
        assert!(
            invalid.ends_with("\nexit 3: could not check\n"),
            "{invalid}"
        );
    }

    #[test]
    fn a_failure_names_its_argument_as_clap_does() {
        let mut cli = <crate::cli::Cli as clap::CommandFactory>::command();
        cli.build();
        let web = cli.find_subcommand("web").expect("the web subcommand");
        let spelled = |id: &str| {
            web.get_arguments()
                .find(|arg| arg.get_id() == id)
                .unwrap_or_else(|| panic!("no `{id}` argument"))
                .to_string()
        };
        assert_eq!(spelled("target"), TARGET_ARGUMENT);
        assert_eq!(spelled("check"), CHECK_ARGUMENT);
        assert_eq!(spelled("ca_cert"), CA_CERT_ARGUMENT);
        assert_eq!(spelled("token_stdin"), TOKEN_STDIN_ARGUMENT);
    }
}
