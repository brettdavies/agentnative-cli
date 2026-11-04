//! A run that ends without a scorecard: the reason, the hints, the next
//! step, and the exit code it returns.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::Path;

use super::exit::{EXIT_COULD_NOT_CHECK, EXIT_FAILURES};
use super::invocation::Invocation;
use super::rows::terminal_safe;
use crate::argv::format_invocation;
use crate::json_error::{NextStep, WEB_SIGN_IN_DOCS};
use crate::spawn_env::{WEB_TOKEN_ENV, WEB_TOKEN_HOST_ENV};
use crate::web_audit::audit_resolver::{OUTSIDE_ITS_CLASS, RESOLVED_TO_METADATA};
use crate::web_audit::credential::{TokenError, TokenSource};
use crate::web_audit::fetch::NOT_HTTPS;
use crate::web_audit::fetch::trust::CaCertError;
use crate::web_audit::locality::{Locality, METADATA_ENDPOINT, classify_literal};
use crate::web_audit::registry::RETIRED_CHECKS;
use crate::web_audit::target::{bare_name_path_form, looks_like_url, redact_userinfo, web_command};
use crate::web_audit::token_host::{InvalidTokenHost, TokenHostSource};
use crate::web_audit::transport::{CERTIFICATE_REJECTION_PREFIX, ROOT_REJECTION_PREFIX};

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
pub(super) const TOKEN_STDIN_ARGUMENT: &str = "--token-stdin";
/// The `--token-host` flag, as clap names it.
const TOKEN_HOST_ARGUMENT: &str = "--token-host <HOST>";

/// `anc audit` on the path a bare name would be if it is not a host, or `None`
/// for a token that names a network target outright.
pub(super) fn audit_path_command(token: &str) -> Option<String> {
    let path = bare_name_path_form(token)?;
    let argv: Vec<OsString> = ["anc", "audit", path.as_str()]
        .iter()
        .map(OsString::from)
        .collect();
    Some(format_invocation(&argv))
}

/// The failure a run ends on when its target gave nothing to score, chosen by
/// the engine's root error. A plaintext refusal, a refused target, and a
/// certificate anc rejects are their own dead ends, each naming its fix. A sniffed
/// bare name can be a mistyped path, and the message is what an agent reads in
/// JSON mode, so it says that there. `sibling` is the target's `www.` or bare
/// sibling when it answered where the target did not.
#[must_use]
pub fn no_answer_failure(
    root_error: &str,
    reason: &str,
    invocation: &Invocation<'_>,
    normalized: &str,
    defaulted_https: bool,
    sibling: Option<&str>,
) -> Failure {
    let typed = redact_userinfo(invocation.target);
    let redirected =
        root_error.starts_with("redirect refused: ") && root_error.ends_with(": not https");
    let mut repeats_the_line = !redirected;
    let mut failure = if root_error == NOT_HTTPS {
        let https = normalized.replacen("http://", "https://", 1);
        insecure_scheme_failure(normalized, reason, Some(invocation.on(&https)))
    } else if redirected {
        insecure_scheme_failure(normalized, reason, None)
    } else if let Some(reason) = answer_outside_its_class(root_error) {
        repeats_the_line = false;
        outside_its_class_failure(invocation.target, reason)
    } else if let Some(reason) = metadata_target_refusal(normalized, root_error) {
        repeats_the_line = false;
        metadata_target_failure(invocation.target, reason)
    } else if root_error.starts_with(ROOT_REJECTION_PREFIX) {
        untrusted_certificate_failure(normalized, root_error, invocation.ca_cert_template(&typed))
    } else if root_error.starts_with(CERTIFICATE_REJECTION_PREFIX) {
        invalid_certificate_failure(
            normalized,
            root_error,
            NextStep::retry(invocation.retry(&typed)),
            sibling,
        )
    } else {
        let next_step = match sibling {
            // A bare run's step has to route as typed, so a sibling the grammar keeps
            // offline keeps the scheme.
            Some(host) if !invocation.web_typed && !looks_like_url(host) => {
                NextStep::fix_target(invocation.on(&format!("https://{host}")))
            }
            Some(host) => NextStep::fix_target(invocation.on(host)),
            None => NextStep::retry(invocation.retry(&typed)),
        };
        let tls_error = root_error.starts_with("TlsError: ").then_some(root_error);
        unreachable_failure(normalized, defaulted_https, next_step, sibling, tls_error)
    };
    if !invocation.web_typed && bare_name_path_form(&typed).is_some() {
        let _ = write!(
            failure.message,
            "; if you meant a local path, {typed} does not exist"
        );
    }
    if invocation.gave_token_stdin() && repeats_the_line {
        failure.message.push_str(
            "; the next step leaves out --token-stdin, because a printed command cannot carry \
             stdin",
        );
    }
    failure
}

/// The target gave the audit nothing to read. The engine's reason is the hosted
/// auditor's wording, which speaks for its own vantage point, so the local run says
/// what is true here instead: nothing on this machine's network path answered, or,
/// with `tls_error`, a server answered and failed the TLS handshake. When the
/// target's `www.` or bare sibling answered, the sibling is the host to audit.
fn unreachable_failure(
    normalized: &str,
    defaulted_https: bool,
    next_step: NextStep,
    sibling: Option<&str>,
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
    let message = match sibling {
        Some(host) => {
            hints.push(format!(
                "{host}, its www. or bare sibling, answered: audit that host instead"
            ));
            format!("{said}; {host} answered")
        }
        None => {
            if tls_error.is_none() {
                hints.push(
                    "check that the server is running and that this machine can reach it"
                        .to_string(),
                );
            }
            said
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
fn untrusted_certificate_failure(normalized: &str, evidence: &str, template: String) -> Failure {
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
        next_step: NextStep::add_ca_cert(template),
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
fn invalid_certificate_failure(
    normalized: &str,
    evidence: &str,
    next_step: NextStep,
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
        next_step,
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: normalized.to_string(),
        successor: None,
    }
}

/// The target is `http`, or its root redirects to `http`: the run ends
/// before any plaintext request, with the engine's no-plaintext reason as
/// the message. `https_command` is the same command on the `https` URL, for
/// an `http` target; a root that redirects to `http` has no form of the
/// command that gets past it.
fn insecure_scheme_failure(
    normalized: &str,
    reason: &str,
    https_command: Option<String>,
) -> Failure {
    let cause = if https_command.is_none() {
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
        next_step: NextStep::fix_target(https_command.unwrap_or_else(|| web_command(&["--help"]))),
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
fn answer_outside_its_class(root_error: &str) -> Option<&str> {
    let reason = root_error.strip_prefix("blocked: ")?;
    reason.contains(OUTSIDE_ITS_CLASS).then_some(reason)
}

/// The target could not be read as an http(s) URL at all.
pub fn invalid_target_failure(token: &str, reason: &str) -> Failure {
    let shown = redact_userinfo(token);
    Failure {
        slug: "invalid-target",
        message: format!("cannot audit {shown}: {reason}"),
        hints: vec![
            "pass a URL or a host, such as `anc web localhost:8787` or `anc web https://anc.dev`"
                .to_string(),
        ],
        next_step: NextStep::fix_target(web_command(&["--help"])),
        exit_code: EXIT_COULD_NOT_CHECK,
        argument: TARGET_ARGUMENT,
        value: shown,
        successor: None,
    }
}

/// The reason the root fetch was refused, when the target is a cloud metadata
/// endpoint: by shape, by what its name resolved to during classification, or by
/// what a name classed by its shape resolved to at connect. Trying again changes
/// none of them.
fn metadata_target_refusal<'a>(normalized: &str, root_error: &'a str) -> Option<&'a str> {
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
fn metadata_target_failure(token: &str, reason: &str) -> Failure {
    refused_target_failure(
        token,
        reason,
        "audit the site's own host: anc web never requests a cloud metadata address",
    )
}

/// A target named by a `localhost`, `.internal` or single-label name that resolved
/// to an address outside the class its name gives it.
fn outside_its_class_failure(token: &str, reason: &str) -> Failure {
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
        next_step: NextStep::show_help(web_command(&["--help"])).with_docs(WEB_SIGN_IN_DOCS),
        exit_code: EXIT_FAILURES,
        argument,
        value: value.to_string(),
        successor: None,
    }
}

/// A named token host is not a URL host, a usage error raised before any
/// request goes out. Userinfo stays out of what it echoes.
pub fn token_host_failure(error: &InvalidTokenHost) -> Failure {
    let (argument, shown, message) = match error.source {
        // The variable sits beside `ANC_WEB_TOKEN`, so a value that fails as a host
        // can be the token itself, put there by a swapped export.
        TokenHostSource::Env => (
            WEB_TOKEN_HOST_ENV,
            "[redacted]".to_string(),
            format!("{WEB_TOKEN_HOST_ENV}'s value is not a URL host"),
        ),
        TokenHostSource::Flag => {
            let shown = redact_userinfo(&error.value);
            let message = if shown == error.value.trim() {
                format!("--token-host `{shown}` is not a URL host")
            } else {
                "--token-host carries a username or password, which a URL host never does"
                    .to_string()
            };
            (TOKEN_HOST_ARGUMENT, shown, message)
        }
    };
    Failure {
        slug: "invalid-token-host",
        message,
        hints: vec![
            "name the MCP endpoint's host, with a port when it is not 443, and no scheme, path, \
             query, or userinfo: `mcp.example.com` or `localhost:8787`"
                .to_string(),
        ],
        next_step: NextStep::show_help(web_command(&["--help"])).with_docs(WEB_SIGN_IN_DOCS),
        exit_code: EXIT_FAILURES,
        argument,
        value: shown,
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
/// next thing to try, then the code and what earned it. A root error can quote what
/// the site sent, so each field is filtered for the terminal.
pub fn format_failure(failure: &Failure) -> String {
    let mut out = format!("error: {}\n", terminal_safe(&failure.message));
    for hint in &failure.hints {
        let _ = writeln!(out, "  {}", terminal_safe(hint));
    }
    if let Some(command) = &failure.next_step.command {
        let _ = writeln!(out, "  next: {}", terminal_safe(command));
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

    fn typed(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn command(failure: &Failure) -> String {
        failure.next_step.command.clone().unwrap_or_default()
    }

    /// The failure an invocation ends on: `root_error`, with `argv`'s first word
    /// after the program deciding whether `web` was typed.
    fn ended(root_error: &str, target: &str, normalized: &str, argv: &[&str]) -> Failure {
        let argv = typed(argv);
        no_answer_failure(
            root_error,
            "the reason",
            &Invocation {
                argv: &argv,
                target,
                web_typed: argv[1] == "web",
                quiet_env: false,
            },
            normalized,
            !target.contains("://"),
            None,
        )
    }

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
    fn an_unreachable_target_whose_sibling_answered_points_at_the_sibling() {
        let sibling = |argv: &[&str]| {
            let argv = typed(argv);
            no_answer_failure(
                "refused",
                "the reason",
                &Invocation {
                    argv: &argv,
                    target: "example.com",
                    web_typed: argv[1] == "web",
                    quiet_env: false,
                },
                "https://example.com/",
                true,
                Some("www.example.com"),
            )
        };
        let failure = sibling(&["anc", "web", "example.com", "--output", "json"]);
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
            json["next_step"]["command"], "anc web www.example.com --output json",
            "{json}"
        );

        let text = format_failure(&failure);
        assert!(text.contains("www.example.com answered"), "{text}");
        assert!(
            text.contains("  next: anc web www.example.com --output json\n"),
            "{text}"
        );

        let plain = sibling(&["anc", "web", "example.com"]);
        assert_eq!(command(&plain), "anc web www.example.com");
        assert!(
            format_failure(&plain).contains("  next: anc web www.example.com\n"),
            "{plain:?}"
        );

        // The sibling's command keeps the run's roots, and the message keeps what the
        // target itself did.
        let argv = typed(&["anc", "web", "example.com", "--ca-cert", "/tmp/ca.pem"]);
        let failed_handshake = no_answer_failure(
            "TlsError: received corrupt message",
            "the reason",
            &Invocation {
                argv: &argv,
                target: "example.com",
                web_typed: true,
                quiet_env: false,
            },
            "https://example.com/",
            false,
            Some("www.example.com"),
        );
        assert_eq!(
            command(&failed_handshake),
            "anc web www.example.com --ca-cert /tmp/ca.pem"
        );
        assert_eq!(
            failed_handshake.message,
            "https://example.com/ did not complete a TLS handshake: \
             TlsError: received corrupt message; www.example.com answered"
        );

        // A bare target stays bare, so following the step reads no token.
        assert_eq!(
            command(&sibling(&["anc", "example.com"])),
            "anc www.example.com"
        );
        // A bare sibling has to route as typed: `.in` reads as a file extension, so
        // the step keeps the scheme that made the target route.
        let argv = typed(&["anc", "https://example.in"]);
        let scheme = no_answer_failure(
            "refused",
            "the reason",
            &Invocation {
                argv: &argv,
                target: "https://example.in",
                web_typed: false,
                quiet_env: false,
            },
            "https://example.in/",
            false,
            Some("www.example.in"),
        );
        assert_eq!(command(&scheme), "anc https://www.example.in");

        let alone = ended(
            "refused",
            "example.com",
            "https://example.com/",
            &["anc", "web", "example.com"],
        );
        assert_eq!(command(&alone), "anc web example.com --verbose");
        assert!(!format_failure(&alone).contains("answered"));
    }

    #[test]
    fn a_retry_command_quotes_a_target_a_shell_would_split() {
        let target = "http://127.0.0.1:9/?a=1&b=2";
        let failure = ended("refused", target, target, &["anc", "web", target]);
        assert_eq!(
            command(&failure),
            "anc web 'http://127.0.0.1:9/?a=1&b=2' --verbose"
        );
        let plain = ended(
            "refused",
            "127.0.0.1:9",
            "http://127.0.0.1:9/",
            &["anc", "web", "127.0.0.1:9"],
        );
        assert_eq!(command(&plain), "anc web 127.0.0.1:9 --verbose");
    }

    #[test]
    fn a_rejected_certificate_names_the_sibling_that_answered() {
        let evidence = "TlsError: certificate rejected (invalid peer certificate: \
                        certificate not valid for name \"example.com\")";
        let argv = typed(&["anc", "web", "example.com", "--ca-cert", "/tmp/ca.pem"]);
        let rejected = |sibling| {
            no_answer_failure(
                evidence,
                "the reason",
                &Invocation {
                    argv: &argv,
                    target: "example.com",
                    web_typed: true,
                    quiet_env: false,
                },
                "https://example.com/",
                false,
                sibling,
            )
        };
        let failure = rejected(Some("www.example.com"));
        assert_eq!(failure.slug, "invalid-certificate");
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
        assert_eq!(
            command(&failure),
            "anc web example.com --ca-cert /tmp/ca.pem --verbose"
        );
        let alone = rejected(None);
        assert!(!alone.message.contains("answered"), "{}", alone.message);
    }

    #[test]
    fn a_failed_handshake_says_the_server_answered() {
        let target = "https://127.0.0.1:9/";
        let failure = ended(
            "TlsError: received corrupt message",
            target,
            target,
            &["anc", "web", target],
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
        let failure = ended(
            evidence,
            "example.com",
            "https://example.com/",
            &["anc", "web", "example.com"],
        );
        assert_eq!(failure.slug, "untrusted-certificate");
        assert!(failure.message.ends_with(evidence), "{}", failure.message);
        assert!(
            format_failure(&failure).contains("may be out of date"),
            "{failure:?}"
        );
    }

    #[test]
    fn no_answer_picks_the_failure_from_the_root_error_and_how_the_target_arrived() {
        let pick = |root_error: &str, target: &str, normalized: &str, web_typed: bool| {
            if web_typed {
                ended(root_error, target, normalized, &["anc", "web", target])
            } else {
                ended(root_error, target, normalized, &["anc", target])
            }
        };
        const PATH_READING: &str = "if you meant a local path, missing.dev does not exist";

        let sniffed = pick("refused", "missing.dev", "https://missing.dev/", false);
        assert_eq!(sniffed.slug, "target-unreachable");
        assert!(
            sniffed.message.contains(PATH_READING),
            "{}",
            sniffed.message
        );
        assert_eq!(command(&sniffed), "anc missing.dev --verbose");

        let named = pick("refused", "missing.dev", "https://missing.dev/", true);
        assert!(!named.message.contains("local path"), "{}", named.message);
        assert_eq!(command(&named), "anc web missing.dev --verbose");

        let port = pick(
            "refused",
            "localhost:8787",
            "https://localhost:8787/",
            false,
        );
        assert!(!port.message.contains("local path"), "{}", port.message);
        assert_eq!(command(&port), "anc localhost:8787 --verbose");

        let scheme = pick(
            "refused",
            "https://missing.dev",
            "https://missing.dev/",
            false,
        );
        assert!(!scheme.message.contains("local path"), "{}", scheme.message);

        let plaintext = pick(NOT_HTTPS, "http://x.dev", "http://x.dev/", true);
        assert_eq!(plaintext.slug, "insecure-scheme");
        assert_eq!(command(&plaintext), "anc web https://x.dev/");
        let bare_plaintext = pick(NOT_HTTPS, "http://x.dev", "http://x.dev/", false);
        assert_eq!(command(&bare_plaintext), "anc https://x.dev/");

        let redirected = pick(
            "redirect refused: http://x.dev/: not https",
            "x.dev",
            "https://x.dev/",
            true,
        );
        assert_eq!(redirected.slug, "insecure-scheme");
        assert_eq!(command(&redirected), "anc web --help");
        assert!(redirected.hints[0].contains("redirects https to http"));

        let rejected = format!("{ROOT_REJECTION_PREFIX} the chain");
        let untrusted = pick(&rejected, "x.dev", "https://x.dev/", true);
        assert_eq!(untrusted.slug, "untrusted-certificate");
        assert_eq!(
            untrusted.next_step.template.as_deref(),
            Some("anc web x.dev --ca-cert <FILE>")
        );
        assert!(
            !untrusted.message.contains("local path"),
            "{}",
            untrusted.message
        );
        let bare_untrusted = pick(&rejected, "x.dev", "https://x.dev/", false);
        assert!(
            bare_untrusted
                .message
                .contains("if you meant a local path, x.dev does not exist"),
            "{}",
            bare_untrusted.message
        );
        let bare_redirect = pick(
            "redirect refused: http://x.dev/: not https",
            "x.dev",
            "https://x.dev/",
            false,
        );
        assert!(
            bare_redirect
                .message
                .contains("if you meant a local path, x.dev does not exist"),
            "{}",
            bare_redirect.message
        );
    }

    #[test]
    fn a_next_step_keeps_the_flags_it_was_typed_with() {
        let target = "127.0.0.1:9";
        let argv = [
            "anc",
            "web",
            target,
            "--no-external-dns",
            "--no-follow",
            "-q",
            "--output",
            "json",
        ];
        let failure = ended("refused", target, "https://127.0.0.1:9/", &argv);
        assert_eq!(
            command(&failure),
            "anc web 127.0.0.1:9 --no-external-dns --no-follow --output json --verbose"
        );

        let failure = ended(
            "refused",
            target,
            "https://127.0.0.1:9/",
            &["anc", "web", target, "-v"],
        );
        assert_eq!(command(&failure), "anc web 127.0.0.1:9 -v");
    }

    #[test]
    fn a_next_step_runs_as_printed() {
        let target = "127.0.0.1:9";
        let normalized = "https://127.0.0.1:9/";
        let rejected = format!("{ROOT_REJECTION_PREFIX} the chain");

        // A flag after `--` is a positional, and clap refuses a second one.
        let dashes = ["anc", "web", "--", target];
        assert_eq!(
            command(&ended("refused", target, normalized, &dashes)),
            "anc web --verbose -- 127.0.0.1:9"
        );
        assert_eq!(
            ended(&rejected, target, normalized, &dashes)
                .next_step
                .template
                .as_deref(),
            Some("anc web --ca-cert <FILE> -- 127.0.0.1:9")
        );

        // `--token-stdin` on a terminal exits 2, so a printed line leaves it out,
        // and the message is what says so in JSON mode too.
        let stdin = ["anc", "web", target, "--token-stdin"];
        let failure = ended("refused", target, normalized, &stdin);
        assert_eq!(command(&failure), "anc web 127.0.0.1:9 --verbose");
        assert!(
            failure.message.contains("--token-stdin"),
            "{}",
            failure.message
        );
        assert_eq!(
            ended(&rejected, target, normalized, &stdin)
                .next_step
                .template
                .as_deref(),
            Some("anc web 127.0.0.1:9 --ca-cert <FILE>")
        );
        let redirect = "redirect refused: http://x/: not https";
        let help = ended(redirect, target, normalized, &stdin);
        assert_eq!(command(&help), "anc web --help");
        assert!(!help.message.contains("--token-stdin"), "{}", help.message);
        let plain = ended("refused", target, normalized, &["anc", "web", target]);
        assert!(
            !plain.message.contains("--token-stdin"),
            "{}",
            plain.message
        );

        // The variable conflicts with `--verbose` whatever its value.
        let argv = typed(&["anc", "web", target, "-q"]);
        let failure = no_answer_failure(
            "refused",
            "reason",
            &Invocation {
                argv: &argv,
                target,
                web_typed: true,
                quiet_env: true,
            },
            normalized,
            true,
            None,
        );
        assert_eq!(command(&failure), "anc web 127.0.0.1:9");
    }

    #[test]
    fn a_failure_prints_no_password_from_the_target() {
        let target = "https://user:secret@127.0.0.1:9/x";
        let normalized = crate::web_audit::target::normalize_target(target).unwrap();
        for root_error in ["refused", ROOT_REJECTION_PREFIX, NOT_HTTPS] {
            let failure = ended(root_error, target, &normalized, &["anc", "web", target]);
            assert!(!failure.message.contains("secret"), "{}", failure.message);
            assert!(!failure.value.contains("secret"), "{}", failure.value);
            let printed = format!("{:?}", failure.next_step);
            assert!(!printed.contains("secret"), "{printed}");
            assert!(printed.contains("127.0.0.1:9/x"), "{printed}");
        }

        let target = "user:secret@staging.internal:8443";
        let failure = ended(
            "refused",
            target,
            "https://staging.internal:8443/",
            &["anc", "web", target],
        );
        assert_eq!(command(&failure), "anc web staging.internal:8443 --verbose");
        assert!(!failure.value.contains("secret"), "{}", failure.value);

        let failure = invalid_target_failure("ftp://user:secret@host/", "the reason");
        assert!(!failure.message.contains("secret"), "{}", failure.message);
        assert_eq!(failure.value, "ftp://host/");
    }

    #[test]
    fn a_failure_cannot_write_an_escape_sequence_to_the_terminal() {
        let rejected = format!("{ROOT_REJECTION_PREFIX} \u{1b}[31mowned\nnext: forged");
        let text = format_failure(&ended(
            &rejected,
            "x.dev",
            "https://x.dev/",
            &["anc", "web", "x.dev"],
        ));
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(
            text.contains("\u{fffd}[31mowned\u{fffd}next: forged"),
            "{text:?}"
        );
    }

    #[test]
    fn the_failure_trailer_names_what_its_exit_code_means() {
        let unknown = format_failure(&unknown_check_failure("no-such-check"));
        assert!(unknown.ends_with("\nexit 2: usage error\n"), "{unknown}");
        let unreachable = format_failure(&ended(
            "refused",
            "127.0.0.1:9",
            "http://127.0.0.1:9/",
            &["anc", "web", "127.0.0.1:9"],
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
        assert_eq!(spelled("token_host"), TOKEN_HOST_ARGUMENT);
    }
}
