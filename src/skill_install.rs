//! `anc skill install|update <host>` — download the hosted skill package,
//! check it against the digest its record names, and swap it into a host's
//! canonical skills directory.
//!
//! Pipeline (ASCII; source comments stay ASCII per repo convention):
//!
//! ```text
//!   clap parse (host, --dry-run, --output)
//!         |
//!         v
//!   resolve_host(SkillHost) -> dest_template
//!         |
//!         v
//!   expand_tilde(dest_template) via $HOME  -- HOME unset --> reason=home-not-set
//!         |
//!         v
//!   check_destination()       -- conflict --> reason=destination-{not-empty,is-file}
//!         |
//!         v
//!   record: curl the record URL            -- no curl ---> reason=curl-not-found
//!           (cached for the whole run)     -- curl fails -> reason=record-unreadable
//!         |                                -- bad shape --> reason=record-invalid
//!         v
//!      dry_run? --yes--> check_writes(), writing nothing -- a write would fail --> reason=write-failed
//!         |              else envelope(would_succeed) -> exit 0
//!         no
//!         v
//!   archive: curl the archive into a file beside the destination
//!         |                                -- curl fails -> reason=download-failed
//!         v                                -- length/SHA-256 differ -> reason=digest-mismatch
//!   read_package(): gunzip, ustar, rules   -- a rule breaks -> reason=package-invalid
//!         |
//!         v
//!   write_package() into .<name>.anc-install-<pid>, then rename into place
//!   (an update moves the old install aside first and restores it on failure)
//!         |                                -- a write fails -> reason=write-failed
//! ```
//!
//! Every error envelope carries a `message` and a `next_step` whose
//! `command` is `anc skill <verb> <host>` for the host that failed, with
//! `--dry-run` on a dry run and without `--output` or `--all`.
//!
//! The record and the archive are fetched and verified once per invocation,
//! so `--all` makes one request for each and extracts once per host. A host
//! whose directory could not take the download does not end that: the next
//! host downloads beside its own destination.
//!
//! The `curl` command line, its environment, and the archive rules are in
//! the `fetch`, `record`, and `archive` modules. `ANC_SKILL_RECORD_URL` replaces
//! the record URL in debug builds only.
//!
//! Never `sh -c` or any shell-mediated invocation: tokens go directly to
//! `curl` via `Command::args`. Never `env_clear()`: it strips `PATH`.

use std::cell::OnceCell;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::cli::OutputFormat;
use crate::error::AppError;
use crate::json_error::NextStep;

mod archive;
mod fetch;
mod record;
mod stage;

use archive::PackageFile;
use fetch::FetchError;
use record::Record;

// `SkillHost`, `KNOWN_HOSTS`, and `resolve_host` are auto-generated at
// build time from `src/skill_install/skill.json`. To add or remove a host,
// edit the JSON file (or run `bash scripts/sync-skill-fixture.sh` to pull
// the upstream site contract) and `cargo build` regenerates this file.
// See `build_support/skill_hosts.rs` for the codegen logic.
include!(concat!(env!("OUT_DIR"), "/generated_hosts.rs"));

/// Snapshot of what `check_destination` found at the resolved path. Drives
/// the JSON envelope's `destination_status` field. `check_destination`
/// returns only `Absent`/`EmptyDir`; conflict cases (`NonEmptyDir`, `File`)
/// are inferred from the corresponding `AppError` variant in the caller, and
/// an update over an installed bundle reports `NonEmptyDir` on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestinationStatus {
    Absent,
    EmptyDir,
    NonEmptyDir,
    File,
}

impl DestinationStatus {
    /// Kebab-case identifier for the JSON envelope `destination_status` field.
    pub fn as_envelope_str(self) -> &'static str {
        match self {
            DestinationStatus::Absent => "absent",
            DestinationStatus::EmptyDir => "empty-dir",
            DestinationStatus::NonEmptyDir => "non-empty-dir",
            DestinationStatus::File => "file",
        }
    }
}

/// Expand a leading `~` or `~/` to `$HOME`. Pure passthrough on inputs that
/// do not start with `~`. `MissingHome` only fires when the input
/// actually begins with `~` and `$HOME` is unset or empty — non-`~` inputs
/// never read the environment.
pub fn expand_tilde(template: &str) -> Result<PathBuf, AppError> {
    let home = std::env::var("HOME").ok();
    expand_tilde_with(template, home.as_deref())
}

/// Pure-function core of [`expand_tilde`]. Tests pass `home` explicitly so
/// they never mutate the process environment (which would race with parallel
/// tests). The public wrapper performs the env lookup.
pub fn expand_tilde_with(template: &str, home: Option<&str>) -> Result<PathBuf, AppError> {
    let needs_home = template == "~" || template.starts_with("~/");
    if !needs_home {
        return Ok(PathBuf::from(template));
    }
    let home = home
        .filter(|s| !s.is_empty())
        .ok_or(AppError::MissingHome)?;
    if template == "~" {
        return Ok(PathBuf::from(home));
    }
    let rest = template
        .strip_prefix("~/")
        .expect("template starts with ~/ per the branch guard");
    let mut p = PathBuf::from(home);
    p.push(rest);
    Ok(p)
}

/// Destination conflict check. Canonicalizes the path so a symlinked
/// skills directory resolves to its real target before the check runs.
/// Returns `Absent`/`EmptyDir` on success; `DestIsFile` for a regular file
/// or a link to nothing, which the swap cannot rename over,
/// `DestNotEmpty` for a populated directory, `DestReadFailed` for any I/O
/// error along the way.
///
/// The destination can change between this check and the swap that follows.
/// The swap is a rename, which fails on a destination that holds files, so
/// the worst outcome is an error and no install.
pub fn check_destination(path: &Path) -> Result<DestinationStatus, AppError> {
    match path.try_exists() {
        Ok(false) if fs::symlink_metadata(path).is_ok() => {
            return Err(AppError::DestIsFile {
                path: path.to_path_buf(),
            });
        }
        Ok(false) => return Ok(DestinationStatus::Absent),
        Ok(true) => {}
        Err(e) => {
            return Err(AppError::DestReadFailed {
                path: path.to_path_buf(),
                source: e,
            });
        }
    }

    let canonical = fs::canonicalize(path).map_err(|e| AppError::DestReadFailed {
        path: path.to_path_buf(),
        source: e,
    })?;

    let metadata = fs::metadata(&canonical).map_err(|e| AppError::DestReadFailed {
        path: canonical.clone(),
        source: e,
    })?;

    if metadata.is_file() {
        return Err(AppError::DestIsFile { path: canonical });
    }

    if metadata.is_dir() {
        let mut entries = fs::read_dir(&canonical).map_err(|e| AppError::DestReadFailed {
            path: canonical.clone(),
            source: e,
        })?;
        if entries.next().is_some() {
            return Err(AppError::DestNotEmpty { path: canonical });
        }
        return Ok(DestinationStatus::EmptyDir);
    }

    // Block / char devices, sockets, fifos — not a place to install into.
    // Treat as a file conflict; the typed reason maps to `destination-is-file`
    // which best describes "this is not the directory we expected".
    Err(AppError::DestIsFile { path: canonical })
}

/// Result envelope shared by both `--output text` and `--output json`.
/// Schema is uniform across success and error paths.
///
/// Field-presence rules:
/// - `would_succeed` — present in dry-run mode only.
/// - `exit_code` — `curl`'s exit status on `record-unreadable` and
///   `download-failed`, `1` (the status `anc` exits with) on
///   `write-failed`, and `0` on a live success. Absent on every other
///   reason: no process ran, or it succeeded.
/// - `reason` — present on error only, from a closed set:
///   `home-not-set`, `destination-not-empty`, `destination-is-file`,
///   `curl-not-found`, `record-unreadable`, `record-invalid`,
///   `download-failed`, `digest-mismatch`, `package-invalid`,
///   `write-failed`.
/// - `path` — on `write-failed`, the path the failed write was creating or
///   moving: the directory the destination goes in, the download file or a
///   file or directory in the staging directory beside the destination, the
///   destination, or, when an update could not move the old install back,
///   where it is. On a dry run, the directory the write would be in.
/// - `message` and `next_step` — present on error only. `message` says what
///   failed; `next_step.command` is `anc skill <verb> <host>` for this
///   host, with `--dry-run` on a dry run and without `--output` or `--all`,
///   and `next_step.action` says when to run it:
///   `retry` (`record-unreadable` and `download-failed` on a `curl` exit a
///   later run can clear: 5, 6, 7, 18, 22, 28, 52, 55, 56, 92),
///   `report-issue` (`record-invalid`, `digest-mismatch`, `package-invalid`,
///   and a refused redirect, `curl` exit 47), or `fix-environment` (every
///   other reason and `curl` exit).
/// - `url`, `digest`, `version` — the archive URL, its SHA-256, and the
///   package version, present once the record was read and accepted.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstallEnvelope {
    pub action: &'static str,
    pub host: &'static str,
    pub mode: &'static str,
    pub command: String,
    pub destination: String,
    pub destination_status: &'static str,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub would_succeed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_step: Option<NextStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// On `write-failed`, the path that has to change before a rerun can
    /// succeed. The text-mode line names it; JSON carries it in `message`.
    #[serde(skip)]
    pub fix: Option<String>,
}

/// The skill's name: the record's `name`, the `SKILL.md` frontmatter name, and
/// the name the install reports.
const SKILL_NAME: &str = "agent-native-cli";

const ACTION_INSTALL: &str = "skill-install";
const ACTION_UPDATE: &str = "skill-update";
const MODE_DRY_RUN: &str = "dry-run";
const MODE_INSTALL: &str = "install";
const STATUS_SUCCESS: &str = "success";
const STATUS_ERROR: &str = "error";

/// The status `anc skill` exits with on an envelope error.
const EXIT_ENVELOPE_ERROR: i32 = 1;

/// `curl` exit statuses a later run can clear: no proxy or host name
/// resolved, no connection, a timeout, a transfer cut short, and 22, an HTTP
/// error status, which includes a 429 or a 5xx.
const CURL_TRANSIENT: &[i32] = &[5, 6, 7, 18, 22, 28, 52, 55, 56, 92];

/// `curl`'s exit status for a redirect `--max-redirs 0` refused: the site
/// serves the record or archive from somewhere it should not.
const CURL_REDIRECT_REFUSED: i32 = 47;

/// `curl`'s exit status when it could not write the download file: a fault
/// of the directory beside one host's destination, not of the package.
const CURL_WRITE_ERROR: i32 = 23;

/// Which verb the envelope answers.
#[derive(Clone, Copy)]
enum Verb {
    Install,
    Update,
}

impl Verb {
    fn action(self) -> &'static str {
        match self {
            Verb::Install => ACTION_INSTALL,
            Verb::Update => ACTION_UPDATE,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Verb::Install => "install",
            Verb::Update => "update",
        }
    }

    /// The command that repeats this verb, so `eval $(anc skill install
    /// --dry-run <host>)` runs the install.
    fn command(self, host: &str) -> String {
        format!("anc skill {} {host}", self.word())
    }

    /// The invocation as it ran, for a step to repeat: a dry run repeats as
    /// a dry run.
    fn invocation(self, host: &str, dry_run: bool) -> String {
        if dry_run {
            format!("anc skill {} --dry-run {host}", self.word())
        } else {
            self.command(host)
        }
    }
}

/// A step of the install that ended in an envelope error.
#[derive(Debug, Clone)]
enum Failure {
    HomeNotSet(String),
    DestinationNotEmpty(String),
    DestinationIsFile(String),
    CurlNotFound,
    RecordUnreadable(i32, String),
    RecordInvalid(String),
    DownloadFailed(i32, String),
    DigestMismatch(String),
    PackageInvalid(String),
    WriteFailed(stage::WriteError),
}

impl Failure {
    fn home_not_set(template: &str) -> Self {
        Failure::HomeNotSet(format!(
            "HOME is not set, so {template} cannot be resolved; set HOME and run the command again"
        ))
    }

    /// `installed` is set when `dest` holds a skill install that `anc skill
    /// update` would replace.
    fn destination_not_empty(installed: bool, host: &str, dest: &str) -> Self {
        Failure::DestinationNotEmpty(if installed {
            format!(
                "{dest} holds a skill install, so nothing was written; `anc skill update {host}` replaces it, and local edits there are lost"
            )
        } else {
            format!(
                "{dest} holds files that are not a skill install anc can replace, so nothing was written; move it away and run the command again"
            )
        })
    }

    fn destination_is_file(dest: &Path) -> Self {
        let what = match fs::read_link(dest) {
            Ok(target) if !dest.exists() => {
                format!("a link to {}, which does not exist", target.display())
            }
            _ => "not a directory".to_string(),
        };
        Failure::DestinationIsFile(format!(
            "{} is {what}, so nothing was written; move it away and run the command again",
            dest.display()
        ))
    }

    fn reason(&self) -> &'static str {
        match self {
            Failure::HomeNotSet(_) => "home-not-set",
            Failure::DestinationNotEmpty(_) => "destination-not-empty",
            Failure::DestinationIsFile(_) => "destination-is-file",
            Failure::CurlNotFound => "curl-not-found",
            Failure::RecordUnreadable(..) => "record-unreadable",
            Failure::RecordInvalid(_) => "record-invalid",
            Failure::DownloadFailed(..) => "download-failed",
            Failure::DigestMismatch(_) => "digest-mismatch",
            Failure::PackageInvalid(_) => "package-invalid",
            Failure::WriteFailed(..) => "write-failed",
        }
    }

    /// `curl`'s exit status, for the two reasons where `curl` ran and
    /// failed, and the status `anc` exits with on a failed write.
    fn exit_code(&self) -> Option<i32> {
        match self {
            Failure::RecordUnreadable(code, _) | Failure::DownloadFailed(code, _) => Some(*code),
            Failure::WriteFailed(..) => Some(EXIT_ENVELOPE_ERROR),
            _ => None,
        }
    }

    fn path(&self) -> Option<&Path> {
        match self {
            Failure::WriteFailed(e) => Some(&e.path),
            _ => None,
        }
    }

    /// The path that has to change before a rerun can succeed.
    fn fix(&self) -> Option<&Path> {
        match self {
            Failure::WriteFailed(e) => Some(&e.fix),
            _ => None,
        }
    }

    fn message(&self) -> String {
        match self {
            Failure::CurlNotFound => {
                "curl is not on PATH; install it and run the command again".to_string()
            }
            Failure::RecordUnreadable(code, url) => format!("curl exit {code} reading {url}"),
            Failure::DownloadFailed(_, m) => m.clone(),
            Failure::HomeNotSet(m)
            | Failure::DestinationNotEmpty(m)
            | Failure::DestinationIsFile(m)
            | Failure::RecordInvalid(m)
            | Failure::DigestMismatch(m)
            | Failure::PackageInvalid(m)
            | Failure::WriteFailed(stage::WriteError { message: m, .. }) => m.clone(),
        }
    }

    /// What to do next: `command` is `invocation`, the one that failed, and
    /// the action says when to run it. A `curl` failure is `retry` only when
    /// a later run can clear it; any other, such as a TLS trust failure or a
    /// local write error, needs this machine changed first.
    fn next_step(&self, invocation: String) -> NextStep {
        match self {
            Failure::RecordUnreadable(code, _) | Failure::DownloadFailed(code, _) => match *code {
                c if CURL_TRANSIENT.contains(&c) => NextStep::skill_retry(invocation),
                CURL_REDIRECT_REFUSED => NextStep::report_issue(invocation),
                _ => NextStep::fix_environment(invocation),
            },
            Failure::RecordInvalid(_) | Failure::DigestMismatch(_) | Failure::PackageInvalid(_) => {
                NextStep::report_issue(invocation)
            }
            Failure::HomeNotSet(_)
            | Failure::DestinationNotEmpty(_)
            | Failure::DestinationIsFile(_)
            | Failure::CurlNotFound
            | Failure::WriteFailed(..) => NextStep::fix_environment(invocation),
        }
    }

    /// One line on stderr naming what failed; the envelope on stdout carries
    /// the typed reason.
    fn report(&self) {
        eprintln!("anc: {}: {}", self.reason(), self.message());
    }
}

impl From<stage::WriteError> for Failure {
    fn from(e: stage::WriteError) -> Self {
        Failure::WriteFailed(e)
    }
}

/// The verified package: the files it holds.
struct Package {
    files: Vec<PackageFile>,
}

/// What one invocation reads once and every host reuses: the record, then
/// the package. A failure is kept as well, so `--all` asks the network once.
struct PackageSource {
    record: OnceCell<Result<Record, Failure>>,
    package: OnceCell<Result<Package, Failure>>,
}

impl PackageSource {
    fn new() -> Self {
        PackageSource {
            record: OnceCell::new(),
            package: OnceCell::new(),
        }
    }

    fn record(&self) -> Result<&Result<Record, Failure>, AppError> {
        if let Some(loaded) = self.record.get() {
            return Ok(loaded);
        }
        let loaded = load_record()?;
        Ok(self.record.get_or_init(|| loaded))
    }

    /// The package for `record`, downloaded into a file beside `dest`. A
    /// download file that could not be created, or that `curl` could not
    /// write, is not kept: the next host downloads beside its own destination.
    fn package(&self, record: &Record, dest: &Path) -> Result<Result<&Package, Failure>, AppError> {
        let loaded = match self.package.get() {
            Some(loaded) => loaded,
            None => match load_package(record, dest)? {
                Err(
                    failure @ (Failure::WriteFailed(..)
                    | Failure::DownloadFailed(CURL_WRITE_ERROR, _)),
                ) => return Ok(Err(failure)),
                loaded => self.package.get_or_init(|| loaded),
            },
        };
        Ok(loaded.as_ref().map_err(Clone::clone))
    }
}

/// A failed step: reported once on stderr, then carried in the envelope.
fn fail<T>(failure: Failure) -> Result<Result<T, Failure>, AppError> {
    failure.report();
    Ok(Err(failure))
}

fn load_record() -> Result<Result<Record, Failure>, AppError> {
    let url = match record::record_url() {
        Ok(url) => url,
        Err(detail) => return fail(Failure::RecordInvalid(detail)),
    };
    let body = match fetch::fetch_record(&url) {
        Ok(Some(body)) => body,
        Ok(None) => {
            return fail(Failure::RecordInvalid(format!(
                "the record is larger than {} bytes",
                record::MAX_RECORD_BYTES
            )));
        }
        Err(FetchError::CurlNotFound) => return fail(Failure::CurlNotFound),
        Err(FetchError::Failed(code)) => return fail(Failure::RecordUnreadable(code, url)),
        Err(FetchError::Io(e)) => return Err(AppError::Io(e)),
    };
    match record::parse_record(&body, &url) {
        Ok(record) => Ok(Ok(record)),
        Err(detail) => fail(Failure::RecordInvalid(detail)),
    }
}

/// Downloads the archive `record` names into a file beside `dest`, whose
/// parent `place` created, checks its length and SHA-256 against the record,
/// and reads it under the archive rules. The file is removed on every path
/// out.
fn load_package(record: &Record, dest: &Path) -> Result<Result<Package, Failure>, AppError> {
    let download = stage::sibling(dest, "download");
    let _cleanup = stage::Cleanup(download.clone());
    if let Err(e) = stage::create_exclusive(&download) {
        return fail(e.into());
    }
    match fetch::download(&record.url, record.size, &download) {
        Ok(()) => {}
        Err(FetchError::CurlNotFound) => return fail(Failure::CurlNotFound),
        Err(FetchError::Failed(fetch::CURL_FILESIZE_EXCEEDED)) => {
            return fail(Failure::DigestMismatch(format!(
                "the download is larger than the {} bytes the record says",
                record.size
            )));
        }
        Err(FetchError::Failed(code)) => {
            let read = format!("curl exit {code} reading {}", record.url);
            let message = if code == CURL_WRITE_ERROR {
                let dir = download.parent().unwrap_or(&download);
                stage::could_not_write(&download, dir, read)
            } else {
                read
            };
            return fail(Failure::DownloadFailed(code, message));
        }
        Err(FetchError::Io(e)) => return Err(AppError::Io(e)),
    }
    let length = fs::metadata(&download)?.len();
    if length != record.size {
        return fail(Failure::DigestMismatch(format!(
            "the download is {length} bytes and the record says {}",
            record.size
        )));
    }
    let bytes = fs::read(&download)?;
    let digest = sha256_digest(&bytes);
    if digest != record.digest {
        return fail(Failure::DigestMismatch(format!(
            "the download hashes to {digest} and the record says {}",
            record.digest
        )));
    }
    match archive::read_package(&bytes) {
        Ok(files) => Ok(Ok(Package { files })),
        Err(detail) => fail(Failure::PackageInvalid(detail)),
    }
}

fn sha256_digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// What an envelope shows before its verdict is known.
struct Frame {
    action: &'static str,
    host: &'static str,
    mode: &'static str,
    command: String,
    /// The invocation that ran, which an error's `next_step` repeats.
    invocation: String,
    destination: String,
    destination_status: &'static str,
}

impl Frame {
    fn envelope(self, failure: Option<&Failure>, record: Option<&Record>) -> InstallEnvelope {
        let dry_run = self.mode == MODE_DRY_RUN;
        let success = failure.is_none();
        InstallEnvelope {
            action: self.action,
            host: self.host,
            mode: self.mode,
            command: self.command,
            destination: self.destination,
            destination_status: self.destination_status,
            status: if success {
                STATUS_SUCCESS
            } else {
                STATUS_ERROR
            },
            would_succeed: dry_run.then_some(success),
            exit_code: match failure {
                Some(f) => f.exit_code(),
                None => (success && !dry_run).then_some(0),
            },
            reason: failure.map(Failure::reason),
            path: failure
                .and_then(Failure::path)
                .map(|p| p.display().to_string()),
            message: failure.map(Failure::message),
            next_step: failure.map(|f| f.next_step(self.invocation)),
            url: record.map(|r| r.url.clone()),
            digest: record.map(|r| r.digest.clone()),
            version: record.map(|r| r.version.clone()),
            fix: failure
                .and_then(Failure::fix)
                .map(|p| p.display().to_string()),
        }
    }
}

type DestCheck = fn(&Path) -> Result<DestinationStatus, AppError>;

/// The install envelope: dry run (reads the record, writes nothing) or the
/// install itself. Internal I/O failures that don't fit the typed reason
/// taxonomy (e.g., `DestReadFailed` from a permission-denied `read_dir`)
/// propagate as `AppError`; `run_hosts` renders them on stderr and exits 2
/// (internal-error reserved per P4).
fn install_one(
    host: SkillHost,
    dry_run: bool,
    source: &PackageSource,
) -> Result<InstallEnvelope, AppError> {
    envelope(
        host,
        Verb::Install,
        dry_run,
        source,
        check_destination,
        false,
    )
}

/// The envelope for `verb`. `replace` is set when the destination holds a
/// bundle that the new package swaps for; `check` reads the destination.
fn envelope(
    host: SkillHost,
    verb: Verb,
    dry_run: bool,
    source: &PackageSource,
    check: DestCheck,
    replace: bool,
) -> Result<InstallEnvelope, AppError> {
    let template = resolve_host(host);
    let host_str = host_envelope_str(host);
    let frame = |destination: String, status: DestinationStatus| Frame {
        action: verb.action(),
        host: host_str,
        mode: if dry_run { MODE_DRY_RUN } else { MODE_INSTALL },
        command: verb.command(host_str),
        invocation: verb.invocation(host_str, dry_run),
        destination,
        destination_status: status.as_envelope_str(),
    };

    // Step 1: tilde expand. MissingHome is an envelope error, not propagated.
    let dest = match expand_tilde(template) {
        Ok(p) => p,
        Err(AppError::MissingHome) => {
            // Without $HOME the resolved destination is unknown. Surface the
            // template (with its literal `~`); destination_status is
            // `absent` because the filesystem was never reached.
            let failure = Failure::home_not_set(template);
            failure.report();
            let frame = frame(template.to_string(), DestinationStatus::Absent);
            return Ok(frame.envelope(Some(&failure), None));
        }
        Err(e) => return Err(e),
    };
    let dest_str = dest.display().to_string();

    // Step 2: destination check. Conflict variants surface as envelope
    // errors; DestReadFailed propagates (internal I/O failure).
    let dest_status = match check(&dest) {
        Ok(s) => s,
        Err(AppError::DestIsFile { .. }) => {
            let failure = Failure::destination_is_file(&dest);
            failure.report();
            let frame = frame(dest_str, DestinationStatus::File);
            return Ok(frame.envelope(Some(&failure), None));
        }
        Err(AppError::DestNotEmpty { .. }) => {
            let failure = Failure::destination_not_empty(holds_bundle(&dest), host_str, &dest_str);
            failure.report();
            let frame = frame(dest_str, DestinationStatus::NonEmptyDir);
            return Ok(frame.envelope(Some(&failure), None));
        }
        Err(e) => return Err(e),
    };

    // Step 3: the record.
    let record = match source.record()? {
        Ok(record) => record,
        Err(failure) => {
            return Ok(frame(dest_str, dest_status).envelope(Some(failure), None));
        }
    };
    // A dry run judges the writes the install would make, and writes nothing.
    if dry_run {
        let target = swap_target(&dest, dest_status)?;
        let failure = stage::check_writes(&dest, &target).err().map(Failure::from);
        if let Some(failure) = &failure {
            failure.report();
        }
        return Ok(frame(dest_str, dest_status).envelope(failure.as_ref(), Some(record)));
    }

    // Step 4: download, verify, stage, and swap in.
    match place(source, record, &dest, dest_status, replace)? {
        Ok(()) => Ok(frame(dest_str, dest_status).envelope(None, Some(record))),
        Err(failure) => Ok(frame(dest_str, dest_status).envelope(Some(&failure), Some(record))),
    }
}

/// Writes the verified package beside `dest` and renames it into place.
/// Nothing reaches `dest` before the package is whole: the download, its
/// checks, and the staging write all come first, and the staging directory
/// is removed on every path out. A write that fails while staging or
/// swapping is `write-failed`.
fn place(
    source: &PackageSource,
    record: &Record,
    dest: &Path,
    status: DestinationStatus,
    replace: bool,
) -> Result<Result<(), Failure>, AppError> {
    // Every host creates its own parent here, before the package that `--all`
    // shares is read, so an unwritable parent is the same error for each.
    if let Err(e) = stage::create_parent(dest) {
        return fail(e.into());
    }
    let package = match source.package(record, dest)? {
        Ok(package) => package,
        Err(failure) => return Ok(Err(failure)),
    };
    let target = swap_target(dest, status)?;
    match stage_and_swap(&package.files, &target, status, replace) {
        Ok(()) => Ok(Ok(())),
        Err(e) => fail(e.into()),
    }
}

/// Where the package is swapped in. An empty destination reached through a
/// link is replaced where the link points, so the link stays what the user
/// made it.
fn swap_target(dest: &Path, status: DestinationStatus) -> std::io::Result<PathBuf> {
    if status == DestinationStatus::EmptyDir {
        fs::canonicalize(dest)
    } else {
        Ok(dest.to_path_buf())
    }
}

fn stage_and_swap(
    files: &[PackageFile],
    target: &Path,
    status: DestinationStatus,
    replace: bool,
) -> Result<(), stage::WriteError> {
    let staging = stage::sibling(target, "install");
    let _cleanup = stage::Cleanup(staging.clone());
    stage::write_package(files, &staging)?;
    if replace {
        let aside = stage::sibling(target, "update");
        stage::swap_in(&staging, target, &aside, |from, to| fs::rename(from, to))
    } else {
        stage::move_in(&staging, target, status == DestinationStatus::EmptyDir)
    }
}

/// Render the envelope as a single-line text command (`anc skill install …`)
/// on a dry run, a confirmation line on success, or a human error line on
/// failure, naming the path to change on `write-failed` and the destination
/// otherwise. Single-line dry-run output is the contract that
/// `eval $(anc skill install --dry-run <host>)` depends on.
pub fn emit_result_text(env: &InstallEnvelope) -> String {
    if env.status == STATUS_SUCCESS {
        match env.mode {
            // Dry-run success: just the command, captures via `eval $(...)`.
            "dry-run" => env.command.clone(),
            // Live install success: short confirmation line on stdout.
            _ => format!("Installed {SKILL_NAME} into {}", env.destination),
        }
    } else {
        let reason = env.reason.unwrap_or("unknown");
        let named = env.fix.as_deref().unwrap_or(&env.destination);
        format!("error: {reason}: {named}")
    }
}

/// Render the envelope as pretty-printed JSON. Pretty-print matches the
/// existing `anc audit --output json` style and keeps grep / `jaq` queries
/// readable. `serde_json::to_string_pretty` is infallible for this struct
/// (no map keys, no non-string keys, no skipped serializer), so we
/// `expect()` rather than propagate.
pub fn emit_result_json(env: &InstallEnvelope) -> String {
    serde_json::to_string_pretty(env)
        .expect("InstallEnvelope serialization is infallible by construction")
}

/// Multi-host wrapper exposed via the top-level `Install` verb (and the
/// hidden `skill install` back-compat path). When `all` is set, iterates
/// every entry in `KNOWN_HOSTS`; otherwise runs the single host. Exit code
/// is `0` for success, `1` for envelope errors (typed reason set), and `2`
/// for an internal I/O failure, reported on stderr (internal-error reserved
/// per P4). Per-host failures are reported in the result stream but do not
/// abort the run — the exit code is the worst observed.
pub fn run_install_multi(
    host: Option<SkillHost>,
    all: bool,
    dry_run: bool,
    output: OutputFormat,
) -> Result<i32, AppError> {
    if !all {
        let Some(host) = host else {
            return Err(AppError::ProjectDetection(anyhow::anyhow!(
                "missing target host; pass <host> or --all"
            )));
        };
        return Ok(run_hosts(
            &[host],
            Verb::Install,
            dry_run,
            output,
            install_one,
        ));
    }
    Ok(run_for_all_hosts(
        Verb::Install,
        dry_run,
        output,
        install_one,
    ))
}

/// Refresh an existing install by swapping the downloaded package in for
/// the destination directory. Only a directory holding the bundle's
/// `SKILL.md` is swapped; a missing destination gets a fresh install, and a
/// regular file, a link to nothing, or other populated directory surfaces
/// `destination-is-file` or `destination-not-empty`.
pub fn run_update_multi(
    host: Option<SkillHost>,
    all: bool,
    dry_run: bool,
    output: OutputFormat,
) -> Result<i32, AppError> {
    if !all {
        let Some(host) = host else {
            return Err(AppError::ProjectDetection(anyhow::anyhow!(
                "missing target host; pass <host> or --all"
            )));
        };
        return Ok(run_hosts(
            &[host],
            Verb::Update,
            dry_run,
            output,
            update_one,
        ));
    }
    Ok(run_for_all_hosts(Verb::Update, dry_run, output, update_one))
}

type HostOp = fn(SkillHost, bool, &PackageSource) -> Result<InstallEnvelope, AppError>;

/// Shared dispatch for `--all`: every host in `KNOWN_HOSTS` order.
fn run_for_all_hosts(verb: Verb, dry_run: bool, output: OutputFormat, op: HostOp) -> i32 {
    use clap::ValueEnum as _;
    run_hosts(SkillHost::value_variants(), verb, dry_run, output, op)
}

/// Runs `op` for each host in order, emits each envelope as it completes,
/// and folds the per-host exit codes into a single worst-case value. One
/// [`PackageSource`] serves every host.
fn run_hosts(
    hosts: &[SkillHost],
    verb: Verb,
    dry_run: bool,
    output: OutputFormat,
    op: HostOp,
) -> i32 {
    let source = PackageSource::new();
    let several = hosts.len() > 1;
    let mut worst = 0;
    for &host in hosts {
        match op(host, dry_run, &source) {
            Ok(envelope) => {
                emit_envelope(&envelope, output.clone());
                if envelope.status != STATUS_SUCCESS {
                    worst = worst.max(EXIT_ENVELOPE_ERROR);
                }
            }
            Err(e) => {
                let host = host_envelope_str(host);
                let invocation = verb.invocation(host, dry_run);
                report_host_error(&e, output.clone(), host, several, invocation);
                worst = worst.max(2);
            }
        }
    }
    worst
}

/// An I/O failure at one host, on stderr: an `error:` line, which names
/// `host` when the run covers `several` hosts, or an `app-error` envelope
/// naming `host` and, when the error names one, the `path` it was reading,
/// whose step repeats `invocation`, the host's own command, once what
/// `message` names is fixed. The hosts after it still run.
fn report_host_error(
    e: &AppError,
    output: OutputFormat,
    host: &str,
    several: bool,
    invocation: String,
) {
    match output {
        OutputFormat::Text if several => eprintln!("error: {host}: {e}"),
        OutputFormat::Text => eprintln!("error: {e}"),
        OutputFormat::Json => {
            let mut fields = serde_json::Map::new();
            fields.insert("host".into(), host.into());
            if let Some(path) = e.path() {
                fields.insert("path".into(), path.display().to_string().into());
            }
            eprintln!(
                "{}",
                crate::json_error::render_error_with(
                    "runtime",
                    "app-error",
                    &e.to_string(),
                    2,
                    &NextStep::fix_environment(invocation),
                    fields,
                )
            );
        }
    }
}

/// Prints the envelope on stdout, except a text-mode dry run that failed:
/// its error line goes to stderr, so `eval $(anc skill install --dry-run
/// <host>)` runs nothing.
fn emit_envelope(envelope: &InstallEnvelope, output: OutputFormat) {
    match output {
        OutputFormat::Text
            if envelope.mode == MODE_DRY_RUN && envelope.status != STATUS_SUCCESS =>
        {
            eprintln!("{}", emit_result_text(envelope));
        }
        OutputFormat::Text => crate::output::emit_line(&emit_result_text(envelope)),
        OutputFormat::Json => crate::output::emit_line(&emit_result_json(envelope)),
    }
}

/// The update envelope: same shape as install, but the action
/// label switches to `skill-update` and an installed bundle at the resolved
/// destination is replaced.
///
/// Replacement scope is narrow: only a directory, not a link to one, that
/// holds the bundle's `SKILL.md` is replaced. Symlinks, regular files, other
/// directories, and missing paths fall through to the install envelope where
/// the typed reasons (`destination-not-empty` / `destination-is-file` /
/// `home-not-set`) surface. The envelope's `destination_status` is what the
/// destination holds when the command runs, so an update that replaces an
/// install reads `non-empty-dir` and one that creates it reads `absent`; a
/// dry run over an installed bundle reports that status and would succeed.
fn update_one(
    host: SkillHost,
    dry_run: bool,
    source: &PackageSource,
) -> Result<InstallEnvelope, AppError> {
    let installed = expand_tilde(resolve_host(host))
        .ok()
        .filter(|dest| holds_bundle(dest));
    let replace = installed.is_some();
    let check: DestCheck = if replace {
        |_| Ok(DestinationStatus::NonEmptyDir)
    } else {
        check_destination
    };
    envelope(host, Verb::Update, dry_run, source, check, replace)
}

/// Whether `dest` is a directory, not a link to one, holding the bundle's
/// `SKILL.md` at its root, so `update` never deletes a path the user typed
/// by mistake or a checkout a link points at.
fn holds_bundle(dest: &Path) -> bool {
    fs::symlink_metadata(dest).is_ok_and(|meta| meta.is_dir()) && dest.join("SKILL.md").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ValueEnum;

    /// `resolve_host` returns the fixture's destination for every variant.
    /// Drives off `KNOWN_HOSTS` so adding a host to `skill.json`
    /// automatically extends coverage. Both `KNOWN_HOSTS` and `resolve_host`
    /// are generated from the same JSON, so this catches codegen regressions
    /// (a wrong destination, a host dropped) that the rest of the suite
    /// would not see.
    #[test]
    fn resolve_host_returns_the_fixture_destination_for_every_variant() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("skill_install/skill.json"))
                .expect("fixture is valid JSON");
        let destinations = fixture
            .get("destinations")
            .and_then(|v| v.as_object())
            .expect("fixture has a destinations map");
        assert_eq!(destinations.len(), KNOWN_HOSTS.len());

        for &host_name in KNOWN_HOSTS {
            let expected = destinations
                .get(host_name)
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| panic!("fixture missing destinations.{host_name}"));
            let host = SkillHost::from_str(host_name, false)
                .unwrap_or_else(|_| panic!("KNOWN_HOSTS entry {host_name:?} unparseable"));

            assert_eq!(resolve_host(host), expected, "destination of {host_name}");
        }
    }

    /// `KNOWN_HOSTS` matches `SkillHost` variant count and names
    /// exactly. Catches the regression where someone adds a variant but
    /// forgets the const, or vice versa, before the next release ships.
    #[test]
    fn known_hosts_matches_skill_host_variant_count_and_names() {
        let variant_names: Vec<String> = SkillHost::value_variants()
            .iter()
            .map(|v| {
                v.to_possible_value()
                    .expect("clap ValueEnum variant always has a possible value")
                    .get_name()
                    .to_string()
            })
            .collect();
        let known: Vec<String> = KNOWN_HOSTS.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(
            variant_names, known,
            "SkillHost variants and KNOWN_HOSTS must stay in lockstep",
        );
    }

    /// Every `KNOWN_HOSTS` entry parses back to a variant that renders to the
    /// same name, so `rename_all = "snake_case"` keeps the surface names equal
    /// to the `destinations` keys.
    #[test]
    fn skill_host_clap_value_names_match_known_hosts() {
        for &expected in KNOWN_HOSTS {
            let parsed = SkillHost::from_str(expected, false)
                .unwrap_or_else(|_| panic!("KNOWN_HOSTS entry {expected:?} not parseable"));
            let rendered = parsed
                .to_possible_value()
                .expect("clap ValueEnum variant always has a possible value")
                .get_name()
                .to_string();
            assert_eq!(rendered, expected);
        }
    }

    /// `expand_tilde("~/.claude/skills/agent-native-cli")` with
    /// `HOME=/home/test` resolves to the canonical absolute path. Uses the
    /// pure helper to avoid mutating process env (which would race with
    /// parallel tests).
    #[test]
    fn expand_tilde_replaces_leading_tilde_slash_with_home() {
        let got = expand_tilde_with("~/.claude/skills/agent-native-cli", Some("/home/test"))
            .expect("HOME present + ~/ prefix should expand cleanly");
        assert_eq!(
            got,
            PathBuf::from("/home/test/.claude/skills/agent-native-cli")
        );
    }

    /// `expand_tilde` with `HOME` unset returns `MissingHome`,
    /// but only when the input begins with `~`.
    #[test]
    fn expand_tilde_missing_home_only_when_input_starts_with_tilde() {
        let err = expand_tilde_with("~/anything", None)
            .expect_err("HOME unset + tilde input should be MissingHome");
        assert!(matches!(err, AppError::MissingHome));

        let err_empty =
            expand_tilde_with("~", Some("")).expect_err("HOME empty string is treated as unset");
        assert!(matches!(err_empty, AppError::MissingHome));
    }

    /// Passthrough contract: paths that don't start with `~` pass
    /// through unchanged regardless of `$HOME`. The hardcoded map only ever
    /// feeds `~`-prefixed templates, so this branch is unreachable in
    /// practice but keeps the contract simple and total .
    #[test]
    fn expand_tilde_no_tilde_passthrough() {
        let got_with_home = expand_tilde_with("/abs/path", Some("/home/test"))
            .expect("non-tilde input never errors");
        assert_eq!(got_with_home, PathBuf::from("/abs/path"));

        let got_without_home =
            expand_tilde_with("/abs/path", None).expect("non-tilde input ignores HOME");
        assert_eq!(got_without_home, PathBuf::from("/abs/path"));
    }

    /// `check_destination` on a nonexistent path returns
    /// `Absent`. A fresh tempdir's child is a deterministic nonexistent
    /// path.
    #[test]
    fn check_destination_absent_for_nonexistent_path() {
        let tmp = tempfile::tempdir().expect("tempdir creation");
        let target = tmp.path().join("does-not-exist");
        let status = check_destination(&target).expect("absent path should be Ok(Absent)");
        assert_eq!(status, DestinationStatus::Absent);
    }

    /// `check_destination` on an empty directory returns
    /// `EmptyDir`.
    #[test]
    fn check_destination_empty_dir() {
        let tmp = tempfile::tempdir().expect("tempdir creation");
        let status = check_destination(tmp.path()).expect("empty tempdir should be Ok(EmptyDir)");
        assert_eq!(status, DestinationStatus::EmptyDir);
    }

    /// `check_destination` on a non-empty directory returns
    /// `DestNotEmpty`.
    #[test]
    fn check_destination_non_empty_dir_errors() {
        let tmp = tempfile::tempdir().expect("tempdir creation");
        std::fs::write(tmp.path().join("placeholder"), b"x").expect("write placeholder");
        let err = check_destination(tmp.path()).expect_err("populated dir should be DestNotEmpty");
        assert!(matches!(err, AppError::DestNotEmpty { .. }));
    }

    /// `check_destination` on a regular file returns `DestIsFile`.
    #[test]
    fn check_destination_regular_file_errors() {
        let tmp = tempfile::tempdir().expect("tempdir creation");
        let target = tmp.path().join("a-file");
        std::fs::write(&target, b"contents").expect("write file");
        let err = check_destination(&target).expect_err("file should be DestIsFile");
        assert!(matches!(err, AppError::DestIsFile { .. }));
    }

    /// Symlink follow via `fs::canonicalize`: a symlink pointing at
    /// a non-empty directory returns `DestNotEmpty`, not the symlink's own
    /// status. A symlinked skills dir resolves to the target before the
    /// conflict check runs.
    #[cfg(unix)]
    #[test]
    fn check_destination_follows_symlink_to_non_empty_dir() {
        let tmp = tempfile::tempdir().expect("tempdir creation");
        let real_dir = tmp.path().join("real");
        std::fs::create_dir(&real_dir).expect("mkdir real");
        std::fs::write(real_dir.join("placeholder"), b"x").expect("populate real");

        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real_dir, &link).expect("symlink real -> link");

        let err = check_destination(&link).expect_err("symlinked non-empty dir is DestNotEmpty");
        assert!(matches!(err, AppError::DestNotEmpty { .. }));
    }

    /// Each failure maps to one reason from the closed set, and only the
    /// two reasons where `curl` ran and failed carry its exit status.
    #[test]
    fn failures_map_to_the_closed_reason_set() {
        let cases = [
            (Failure::CurlNotFound, "curl-not-found", None),
            (
                Failure::RecordUnreadable(22, String::new()),
                "record-unreadable",
                Some(22),
            ),
            (Failure::RecordInvalid("x".into()), "record-invalid", None),
            (
                Failure::DownloadFailed(7, String::new()),
                "download-failed",
                Some(7),
            ),
            (Failure::DigestMismatch("x".into()), "digest-mismatch", None),
            (Failure::PackageInvalid("x".into()), "package-invalid", None),
        ];
        for (failure, reason, exit_code) in cases {
            assert_eq!(failure.reason(), reason);
            assert_eq!(failure.exit_code(), exit_code, "{reason}");
        }
    }

    /// Each reason names the action its `next_step` takes, and the step's
    /// command is the invocation that failed.
    #[test]
    fn each_failure_names_the_action_of_its_next_step() {
        let cases = [
            (Failure::home_not_set("~/x"), "fix-environment"),
            (
                Failure::destination_not_empty(true, "codex", "/x"),
                "fix-environment",
            ),
            (
                Failure::destination_is_file(Path::new("/x")),
                "fix-environment",
            ),
            (Failure::CurlNotFound, "fix-environment"),
            (Failure::RecordUnreadable(7, String::new()), "retry"),
            (Failure::DownloadFailed(22, String::new()), "retry"),
            (Failure::RecordUnreadable(47, String::new()), "report-issue"),
            (
                Failure::DownloadFailed(60, String::new()),
                "fix-environment",
            ),
            (Failure::RecordInvalid("x".into()), "report-issue"),
            (Failure::DigestMismatch("x".into()), "report-issue"),
            (Failure::PackageInvalid("x".into()), "report-issue"),
            (
                Failure::WriteFailed(stage::WriteError {
                    path: PathBuf::from("/x"),
                    fix: PathBuf::from("/"),
                    message: "x".into(),
                }),
                "fix-environment",
            ),
        ];
        for (failure, action) in cases {
            let step = serde_json::to_value(failure.next_step("anc skill install codex".into()))
                .expect("a step serializes");
            assert_eq!(step["action"], action, "{}", failure.reason());
            assert_eq!(step["command"], "anc skill install codex");
        }
    }

    /// The sha256 digest renders in the record's `sha256:<hex>` form.
    #[test]
    fn digests_render_as_lowercase_hex_with_the_algorithm_prefix() {
        assert_eq!(
            sha256_digest(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
