//! Downloads through a spawned `curl`: the record into memory, the archive
//! into a file. `curl` ships with macOS, mainstream Linux distributions, and
//! Windows 10 and later, which keeps a TLS stack out of the default build.
//!
//! The command line fixes what a download may do. `-q` comes first, so no
//! `.curlrc` is read. The protocol flags allow `https` only, or `http` to a
//! loopback URL, and follow no redirect. `--fail` turns an HTTP error status
//! into an exit status, `--globoff` keeps a URL one request, and
//! `--max-filesize` and `--max-time` bound the transfer. The user's proxy variables stay in the environment.

use std::ffi::OsString;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::spawn_env::withhold_anc_secrets;

use super::record::MAX_RECORD_BYTES;

const MAX_TIME_SECONDS: &str = "60";
/// `curl`'s exit status when a body is larger than `--max-filesize`.
pub const CURL_FILESIZE_EXCEEDED: i32 = 63;

/// Why a download did not produce its bytes.
#[derive(Debug)]
pub enum FetchError {
    /// `curl` is not on `PATH`.
    CurlNotFound,
    /// `curl` ran and exited with this status.
    Failed(i32),
    /// `curl` could not be started, or its output could not be read.
    Io(std::io::Error),
}

/// The arguments of one download, in order: `url` last, `output` (a file to
/// write, or standard output) before it.
pub fn curl_args(url: &str, max_filesize: u64, output: Option<&Path>) -> Vec<OsString> {
    let protocol = if url.starts_with("https://") {
        "=https"
    } else {
        "=http"
    };
    let mut args: Vec<OsString> = [
        "-q",
        "--proto",
        protocol,
        "--proto-redir",
        protocol,
        "--location",
        "--max-redirs",
        "0",
        "--fail",
        "--globoff",
        "--silent",
        "--show-error",
        "--max-filesize",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(max_filesize.to_string().into());
    args.push("--max-time".into());
    args.push(MAX_TIME_SECONDS.into());
    if let Some(path) = output {
        args.push("--output".into());
        args.push(path.into());
    }
    args.push(url.into());
    args
}

fn curl_command(url: &str, max_filesize: u64, output: Option<&Path>) -> Command {
    let mut cmd = Command::new("curl");
    cmd.args(curl_args(url, max_filesize, output));
    cmd.stdin(Stdio::null());
    withhold_anc_secrets(&mut cmd);
    cmd
}

fn spawn_error(e: std::io::Error) -> FetchError {
    if e.kind() == std::io::ErrorKind::NotFound {
        FetchError::CurlNotFound
    } else {
        FetchError::Io(e)
    }
}

/// Reads the record at `url` into memory: `Some(body)`, or `None` when the
/// body is larger than [`MAX_RECORD_BYTES`].
pub fn fetch_record(url: &str) -> Result<Option<Vec<u8>>, FetchError> {
    let mut child = curl_command(url, MAX_RECORD_BYTES as u64, None)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(spawn_error)?;
    let mut body = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("stdout is piped")
        .take(MAX_RECORD_BYTES as u64 + 1)
        .read_to_end(&mut body);
    if let Err(e) = read {
        let _ = child.kill();
        let _ = child.wait();
        return Err(FetchError::Io(e));
    }
    if body.len() > MAX_RECORD_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(None);
    }
    let status = child.wait().map_err(FetchError::Io)?;
    match status.code() {
        Some(0) => Ok(Some(body)),
        Some(CURL_FILESIZE_EXCEEDED) => Ok(None),
        code => Err(FetchError::Failed(code.unwrap_or(-1))),
    }
}

/// Downloads `url` into the file at `output`, which `curl` truncates and
/// writes. `size` bounds the transfer.
pub fn download(url: &str, size: u64, output: &Path) -> Result<(), FetchError> {
    let status = curl_command(url, size, Some(output))
        .status()
        .map_err(spawn_error)?;
    match status.code() {
        Some(0) => Ok(()),
        code => Err(FetchError::Failed(code.unwrap_or(-1))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: Vec<OsString>) -> Vec<String> {
        args.into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_https_record_vector_is_pinned() {
        assert_eq!(
            strings(curl_args("https://anc.dev/skill.json", 1048576, None)),
            [
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--location",
                "--max-redirs",
                "0",
                "--fail",
                "--globoff",
                "--silent",
                "--show-error",
                "--max-filesize",
                "1048576",
                "--max-time",
                "60",
                "https://anc.dev/skill.json",
            ]
        );
    }

    #[test]
    fn the_loopback_archive_vector_is_pinned() {
        assert_eq!(
            strings(curl_args(
                "http://127.0.0.1:8787/a.tar.gz",
                276011,
                Some(Path::new("/h/.skills/.agent-native-cli.anc-download-1"))
            )),
            [
                "-q",
                "--proto",
                "=http",
                "--proto-redir",
                "=http",
                "--location",
                "--max-redirs",
                "0",
                "--fail",
                "--globoff",
                "--silent",
                "--show-error",
                "--max-filesize",
                "276011",
                "--max-time",
                "60",
                "--output",
                "/h/.skills/.agent-native-cli.anc-download-1",
                "http://127.0.0.1:8787/a.tar.gz",
            ]
        );
    }

    #[test]
    fn curl_runs_with_no_shell_and_without_the_web_token() {
        let cmd = curl_command("https://anc.dev/skill.json", 10, None);
        assert_eq!(cmd.get_program(), "curl");
        let envs: Vec<_> = cmd.get_envs().collect();
        let mut withheld = Command::new("curl");
        crate::spawn_env::withhold_anc_secrets(&mut withheld);
        let secrets: Vec<_> = withheld.get_envs().collect();
        assert!(
            secrets.contains(&(std::ffi::OsStr::new(crate::spawn_env::WEB_TOKEN_ENV), None)),
            "{secrets:?}"
        );
        assert_eq!(
            envs, secrets,
            "curl changes no variable but the removal of anc's own secrets, so the proxy variables stay"
        );
    }
}
