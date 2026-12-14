//! Audits of this repository, run once per invocation and a few at a time.
//!
//! An audit of this repository is the heaviest spawn in the suite: its source
//! layer parses every file in the crate, about 7 CPU-seconds in a debug
//! build. libtest runs one test per core, and parallel agents run several test
//! runs on one machine at once, so unbounded these audits stack up by the
//! hundreds on a shared server. [`self_audit`] runs each distinct invocation
//! once per test binary under `cargo test` and once per run under
//! cargo-nextest, on one source-audit thread, and holds one of [`SLOTS`]
//! machine-wide slots while it runs.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Output};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use assert_cmd::Command;

/// How many audits of this repository may run at once on one machine, across
/// every test binary and every test run. Four is a GitHub-hosted runner's
/// core count, so CI keeps its parallelism, and it holds this suite to a
/// quarter of a 16-core shared server.
pub const SLOTS: usize = 4;

/// One held slot: an exclusive lock on one slot file, released on drop.
pub struct AuditSlot {
    _lock: File,
}

/// Wait for a free slot and hold it. The slot files live in the system temp
/// directory, so every test process on the machine counts against the same
/// [`SLOTS`]; a lock dies with the process that held it, so a killed run
/// frees its slots.
pub fn audit_slot() -> AuditSlot {
    let dir = slot_dir();
    loop {
        for slot in 0..SLOTS {
            let path = dir.join(format!("slot-{slot}"));
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .unwrap_or_else(|e| panic!("open audit slot {}: {e}", path.display()));
            match file.try_lock() {
                Ok(()) => return AuditSlot { _lock: file },
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => panic!("lock audit slot {}: {e}", path.display()),
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn slot_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("anc-test-audit-slots");
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|e| panic!("create audit slot directory {}: {e}", dir.display()));
    dir
}

/// `anc <args>` from the package root, which is this repository under
/// `cargo test`. Every test asking for the same arguments shares one run.
/// The run reads source on one thread (`AGENTNATIVE_JOBS=1`), so a slot holds
/// one core and [`SLOTS`] bounds the cores these audits take.
pub fn self_audit(args: &[&str]) -> Output {
    self_audit_with_env(args, &[])
}

/// [`self_audit`] with `envs` set on the spawned `anc`.
pub fn self_audit_with_env(args: &[&str], envs: &[(&str, &str)]) -> Output {
    type Key = (Vec<String>, Vec<(String, String)>);
    static RUNS: OnceLock<Mutex<HashMap<Key, Arc<OnceLock<Output>>>>> = OnceLock::new();

    let key = (
        args.iter().map(|arg| (*arg).to_owned()).collect(),
        envs.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    );
    let run = Arc::clone(
        RUNS.get_or_init(Mutex::default)
            .lock()
            .expect("self-audit registry")
            .entry(key.clone())
            .or_default(),
    );
    run.get_or_init(|| {
        let bin = assert_cmd::cargo::cargo_bin("anc");
        once_per_run(shared_result(&bin, &key), || {
            let _slot = audit_slot();
            Command::new(&bin)
                .env("AGENTNATIVE_HOME_CONFIG", super::empty_home_config())
                .env("AGENTNATIVE_JOBS", "1")
                .envs(envs.iter().copied())
                .args(args)
                .output()
                .expect("spawn anc")
        })
    })
    .clone()
}

/// The file that holds this audit's result for every test process of one
/// cargo-nextest run, which starts a process per test. The name hashes the
/// arguments with the `anc` binary's path, size, and modification time, under
/// a directory named for the run, so no other build and no later run reads
/// it. `None` outside nextest: `cargo test` runs a binary's tests in one
/// process, where the registry above shares each audit.
fn shared_result(bin: &Path, key: &impl Hash) -> Option<PathBuf> {
    let run_id = std::env::var_os("NEXTEST_RUN_ID")?;
    let build = std::fs::metadata(bin)
        .unwrap_or_else(|e| panic!("read the metadata of {}: {e}", bin.display()));
    let modified = build
        .modified()
        .unwrap_or_else(|e| panic!("read the modification time of {}: {e}", bin.display()));
    let mut hasher = DefaultHasher::new();
    (bin, build.len(), modified, key).hash(&mut hasher);
    let dir = std::env::temp_dir()
        .join("anc-test-self-audits")
        .join(run_id);
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|e| panic!("create directory {}: {e}", dir.display()));
    Some(dir.join(format!("{:016x}", hasher.finish())))
}

/// Runs `audit` unless another process already wrote `result`, holding an
/// exclusive lock beside it so concurrent callers wait for the first. The
/// result appears by rename, so a process killed mid-write leaves nothing a
/// later caller would read.
pub fn once_per_run(result: Option<PathBuf>, audit: impl FnOnce() -> Output) -> Output {
    let Some(result) = result else {
        return audit();
    };
    let lock_path = result.with_extension("lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .unwrap_or_else(|e| panic!("open {}: {e}", lock_path.display()));
    lock.lock()
        .unwrap_or_else(|e| panic!("lock {}: {e}", lock_path.display()));
    match std::fs::read(&result) {
        Ok(bytes) => return decode(&bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => panic!("read {}: {e}", result.display()),
    }
    let output = audit();
    let partial = result.with_extension(format!("partial-{}", std::process::id()));
    std::fs::write(&partial, encode(&output))
        .unwrap_or_else(|e| panic!("write {}: {e}", partial.display()));
    std::fs::rename(&partial, &result)
        .unwrap_or_else(|e| panic!("rename {} into place: {e}", partial.display()));
    output
}

/// A header line of the raw exit status and the stdout length, then stdout,
/// then stderr.
fn encode(output: &Output) -> Vec<u8> {
    let mut bytes = format!("{} {}\n", raw_status(output.status), output.stdout.len()).into_bytes();
    bytes.extend_from_slice(&output.stdout);
    bytes.extend_from_slice(&output.stderr);
    bytes
}

fn decode(bytes: &[u8]) -> Output {
    let newline = bytes
        .iter()
        .position(|&b| b == b'\n')
        .expect("self-audit result header");
    let header = std::str::from_utf8(&bytes[..newline]).expect("self-audit result header");
    let (status, stdout_len) = header.split_once(' ').expect("self-audit result header");
    let (stdout, stderr) =
        bytes[newline + 1..].split_at(stdout_len.parse().expect("self-audit result stdout length"));
    Output {
        status: status_from_raw(status.parse().expect("self-audit result status")),
        stdout: stdout.to_vec(),
        stderr: stderr.to_vec(),
    }
}

#[cfg(unix)]
fn raw_status(status: ExitStatus) -> i32 {
    std::os::unix::process::ExitStatusExt::into_raw(status)
}

#[cfg(unix)]
fn status_from_raw(raw: i32) -> ExitStatus {
    std::os::unix::process::ExitStatusExt::from_raw(raw)
}

#[cfg(windows)]
fn raw_status(status: ExitStatus) -> i32 {
    status
        .code()
        .expect("a Windows process always has an exit code")
}

#[cfg(windows)]
fn status_from_raw(raw: i32) -> ExitStatus {
    std::os::windows::process::ExitStatusExt::from_raw(raw as u32)
}
