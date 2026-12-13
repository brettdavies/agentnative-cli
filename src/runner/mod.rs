mod group;
pub mod help_probe;
#[cfg(target_os = "linux")]
mod orphans;

pub use help_probe::{CommandBlock, HelpOutput};

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

#[cfg(unix)]
use anyhow::Context;
use anyhow::{Result, bail};

use crate::spawn_env::{withhold_anc_secrets, withhold_display};
use group::ProbeGroup;

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

/// Outcome classification for a binary execution.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // Crash is only constructed on unix (via ExitStatusExt::signal)
pub enum RunStatus {
    Ok,
    Timeout,
    Crash { signal: i32 },
    NotFound,
    PermissionDenied,
    Error(String),
}

/// Result of running a binary, including captured output.
#[derive(Debug, Clone)]
pub struct RunResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub status: RunStatus,
    /// Whether stdout was truncated due to exceeding the capture limit.
    #[allow(dead_code)]
    pub stdout_truncated: bool,
    /// Whether stderr was truncated due to exceeding the capture limit.
    #[allow(dead_code)]
    pub stderr_truncated: bool,
}

/// Maximum bytes to capture from stdout/stderr (1 MB).
const MAX_OUTPUT_BYTES: usize = 1_048_576;

type CacheKey = (Vec<String>, Vec<(String, String)>);

fn cache_key(args: &[&str], env_overrides: &[(&str, &str)]) -> CacheKey {
    (
        args.iter().map(|s| (*s).to_owned()).collect(),
        env_overrides
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    )
}

/// Executes a binary with timeout, result caching, and partial-read support.
#[derive(Debug)]
pub struct BinaryRunner {
    binary: PathBuf,
    timeout: Duration,
    cache: RefCell<HashMap<CacheKey, RunResult>>,
}

/// The terminal environment every probe runs in.
///
/// A probe inherits the operator's shell otherwise, and a tool reads these to
/// decide how to wrap its help, whether to colour it, and whether to page it, so
/// the same tool audited from a terminal and from a scorer would be graded on
/// different text. Fixing them makes a verdict a property of the tool.
///
/// `TERM=dumb` suppresses cursor and colour control sequences, `COLUMNS=80`
/// fixes the wrap width the help parsers read, and `PAGER=cat` keeps a tool that
/// pipes its help from blocking on a pager or emitting its escapes. `NO_COLOR`
/// is the same intent and predates the rest.
///
/// Not `env_clear`: that drops `PATH` and the tool stops resolving its own
/// helpers. A caller's own override is applied after these and still wins.
const PROBE_ENV: &[(&str, &str)] = &[
    ("NO_COLOR", "1"),
    ("TERM", "dumb"),
    ("COLUMNS", "80"),
    ("PAGER", "cat"),
];

/// Have the runner end what its probes orphan. On Linux anc becomes a child
/// subreaper, so a process a probe moved out of its process group, with
/// `setsid` or a double fork, is reparented to anc rather than to PID 1, and
/// the runner kills it once the probe ends. Elsewhere this does nothing, and
/// the process-group kill is the containment.
///
/// Call it only where every child anc starts from then on is a probe: after
/// each probe the runner kills every other child of anc it finds.
pub fn adopt_orphans() {
    #[cfg(target_os = "linux")]
    orphans::adopt();
}

impl BinaryRunner {
    /// Create a new runner, validating the binary exists and is executable.
    pub fn new(binary: PathBuf, timeout: Duration) -> Result<Self> {
        if !binary.exists() {
            bail!("binary not found: {}", binary.display());
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(&binary)
                .with_context(|| format!("cannot stat binary: {}", binary.display()))?;
            if meta.permissions().mode() & 0o111 == 0 {
                bail!("binary is not executable: {}", binary.display());
            }
        }

        Ok(Self {
            binary,
            timeout,
            cache: RefCell::new(HashMap::new()),
        })
    }

    /// File stem of the binary this runner spawns: `anc` for `target/debug/anc`
    /// and for `anc.exe`. The stem rather than the file name because the help
    /// probe compares it against the bare token on a `Usage:` line, which
    /// never carries an extension.
    pub fn binary_stem(&self) -> Option<&str> {
        self.binary.file_stem().and_then(|stem| stem.to_str())
    }

    /// Run the binary with the given args and env overrides.
    ///
    /// Results are cached by (args, env_overrides). `NO_COLOR=1` is always set.
    pub fn run(&self, args: &[&str], env_overrides: &[(&str, &str)]) -> RunResult {
        if let Some(cached) = self.cached(args, env_overrides) {
            return cached;
        }

        let result = self.spawn_and_wait(args, env_overrides);

        self.cache
            .borrow_mut()
            .insert(cache_key(args, env_overrides), result.clone());
        result
    }

    /// The result of an earlier [`run`](Self::run) with these args and env
    /// overrides, without spawning the binary.
    pub fn cached(&self, args: &[&str], env_overrides: &[(&str, &str)]) -> Option<RunResult> {
        self.cache
            .borrow()
            .get(&cache_key(args, env_overrides))
            .cloned()
    }

    /// Run the binary but read only `read_bytes` from stdout, then drop the
    /// handle (triggering SIGPIPE on the child). The status says how the probe
    /// ended, `Timeout` when the runner killed it at its deadline. Not cached.
    pub fn run_partial(&self, args: &[&str], read_bytes: usize) -> RunResult {
        let mut cmd = self.probe_command(args);

        let (mut child, mut group) = match ProbeGroup::spawn(|| Self::spawn_with_retry(&mut cmd)) {
            Ok(started) => started,
            Err(e) => return Self::classify_spawn_error(e),
        };

        // The read runs on its own thread so the deadline bounds a probe that
        // writes less than `read_bytes` and keeps its output open. The reader
        // drops stdout after `read_bytes`, which may SIGPIPE the probe.
        let stdout_reader = OutputReader::spawn(child.stdout.take(), read_bytes);
        let stderr_reader = OutputReader::spawn(child.stderr.take(), MAX_OUTPUT_BYTES + 1);
        let waited = self.wait_or_kill(&mut child);
        group.kill();
        let read_deadline = Instant::now() + READ_GRACE;
        let stdout = stdout_reader.take(read_deadline);
        let (stderr_output, stderr_truncated) = capped_text(stderr_reader.take(read_deadline));

        let stdout_str = String::from_utf8_lossy(&stdout).into_owned();

        match waited {
            Waited::Killed => RunResult {
                exit_code: None,
                stdout: stdout_str,
                stderr: stderr_output,
                status: RunStatus::Timeout,
                stdout_truncated: false,
                stderr_truncated,
            },
            Waited::Ended(status) => {
                Self::classify_exit(status, stdout_str, stderr_output, false, stderr_truncated)
            }
        }
    }

    /// Wait for `child` to exit, and kill it once the runner's timeout has
    /// passed: a probe that writes nothing more never gets the SIGPIPE a
    /// partial read relies on.
    fn wait_or_kill(&self, child: &mut Child) -> Waited {
        let deadline = Instant::now() + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Waited::Ended(Some(status)),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Waited::Killed;
                }
                Err(_) => return Waited::Ended(None),
            }
        }
    }

    /// The command a probe of this binary runs: no stdin, captured output,
    /// [`PROBE_ENV`], none of anc's secrets or the operator's display, and a
    /// process group of its own.
    fn probe_command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.binary);
        withhold_display(withhold_anc_secrets(&mut cmd));
        ProbeGroup::isolate(&mut cmd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .envs(PROBE_ENV.iter().copied());
        cmd
    }

    fn spawn_and_wait(&self, args: &[&str], env_overrides: &[(&str, &str)]) -> RunResult {
        let mut cmd = self.probe_command(args);
        for (k, v) in env_overrides {
            cmd.env(k, v);
        }

        let (mut child, mut group) = match ProbeGroup::spawn(|| Self::spawn_with_retry(&mut cmd)) {
            Ok(started) => started,
            Err(e) => return Self::classify_spawn_error(e),
        };

        // Take stdout/stderr handles so reader threads own them.
        let stdout_handle = child.stdout.take();
        let stderr_handle = child.stderr.take();

        // Wrap child in Arc<Mutex> for shared access between timeout + main thread.
        let child = Arc::new(Mutex::new(child));

        // Reader threads — cap at MAX_OUTPUT_BYTES + 1 to detect truncation.
        let stdout_reader = OutputReader::spawn(stdout_handle, MAX_OUTPUT_BYTES + 1);

        let stderr_reader = OutputReader::spawn(stderr_handle, MAX_OUTPUT_BYTES + 1);

        // Condvar-based timeout: the timeout thread sleeps until either the
        // child exits (signaled via condvar) or the deadline expires.
        // The poll loop uses try_wait so it never holds the child mutex for long.
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let done_for_timeout = Arc::clone(&done);
        let timed_out = Arc::new(Mutex::new(false));
        let timed_out_clone = Arc::clone(&timed_out);
        let timeout = self.timeout;
        let child_for_timeout = Arc::clone(&child);

        let timeout_thread = std::thread::spawn(move || {
            let (lock, cvar) = &*done_for_timeout;
            let guard = lock.lock().expect("mutex poisoned");
            // Check done flag first — if the child already exited before we
            // started, the condvar notification was already sent and would be lost.
            if *guard {
                return;
            }
            let (guard, timeout_result) =
                cvar.wait_timeout(guard, timeout).expect("mutex poisoned");
            if !*guard && timeout_result.timed_out() {
                // Kill before raising the flag. Once the poll loop sees the
                // flag it blocks in `wait()` while holding the child lock, so a
                // kill attempted after the flag could not take the lock and the
                // child would run to its natural exit.
                if let Ok(mut c) = child_for_timeout.lock() {
                    let _ = c.kill();
                }
                *timed_out_clone.lock().expect("mutex poisoned") = true;
            }
        });

        // Poll for child exit with short sleeps — never holds child mutex long,
        // so the timeout thread can always acquire it to kill.
        let exit_status = loop {
            {
                let mut c = child.lock().expect("mutex poisoned");
                match c.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => {}
                    Err(_) => break None,
                }
            } // mutex released here
            if *timed_out.lock().expect("mutex poisoned") {
                let _ = child.lock().expect("mutex poisoned").wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // A leftover that inherited the output pipes holds them open, so the
        // group dies before the reads are taken.
        group.kill();

        // Signal the timeout thread to wake up and exit immediately.
        {
            let (lock, cvar) = &*done;
            *lock.lock().expect("mutex poisoned") = true;
            cvar.notify_one();
        }
        crate::panics::raise(timeout_thread.join());

        let read_deadline = Instant::now() + READ_GRACE;
        let (stdout, stdout_truncated) = capped_text(stdout_reader.take(read_deadline));
        let (stderr, stderr_truncated) = capped_text(stderr_reader.take(read_deadline));

        let was_timeout = *timed_out.lock().expect("mutex poisoned");

        if was_timeout {
            return RunResult {
                exit_code: None,
                stdout,
                stderr,
                status: RunStatus::Timeout,
                stdout_truncated,
                stderr_truncated,
            };
        }

        Self::classify_exit(
            exit_status,
            stdout,
            stderr,
            stdout_truncated,
            stderr_truncated,
        )
    }

    /// Spawn a command, retrying on ETXTBSY (errno 26) up to 50 times.
    /// ETXTBSY occurs when the executable was just written and the kernel
    /// hasn't fully released the write reference.
    fn spawn_with_retry(cmd: &mut Command) -> Result<std::process::Child, std::io::Error> {
        const MAX_RETRIES: u32 = 50;
        for attempt in 0..MAX_RETRIES {
            match cmd.spawn() {
                Ok(child) => return Ok(child),
                Err(e) if e.raw_os_error() == Some(26) && attempt < MAX_RETRIES - 1 => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }

    fn classify_spawn_error(e: std::io::Error) -> RunResult {
        let status = match e.kind() {
            std::io::ErrorKind::NotFound => RunStatus::NotFound,
            std::io::ErrorKind::PermissionDenied => RunStatus::PermissionDenied,
            _ => RunStatus::Error(e.to_string()),
        };
        RunResult {
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            status,
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    #[cfg(unix)]
    fn classify_exit(
        exit_status: Option<std::process::ExitStatus>,
        stdout: String,
        stderr: String,
        stdout_truncated: bool,
        stderr_truncated: bool,
    ) -> RunResult {
        match exit_status {
            Some(status) => {
                if let Some(sig) = status.signal() {
                    RunResult {
                        exit_code: None,
                        stdout,
                        stderr,
                        status: RunStatus::Crash { signal: sig },
                        stdout_truncated,
                        stderr_truncated,
                    }
                } else {
                    RunResult {
                        exit_code: status.code(),
                        stdout,
                        stderr,
                        status: RunStatus::Ok,
                        stdout_truncated,
                        stderr_truncated,
                    }
                }
            }
            None => RunResult {
                exit_code: None,
                stdout,
                stderr,
                status: RunStatus::Error("failed to wait on child".into()),
                stdout_truncated,
                stderr_truncated,
            },
        }
    }

    #[cfg(not(unix))]
    fn classify_exit(
        exit_status: Option<std::process::ExitStatus>,
        stdout: String,
        stderr: String,
        stdout_truncated: bool,
        stderr_truncated: bool,
    ) -> RunResult {
        match exit_status {
            Some(status) => RunResult {
                exit_code: status.code(),
                stdout,
                stderr,
                status: RunStatus::Ok,
                stdout_truncated,
                stderr_truncated,
            },
            None => RunResult {
                exit_code: None,
                stdout,
                stderr,
                status: RunStatus::Error("failed to wait on child".into()),
                stdout_truncated,
                stderr_truncated,
            },
        }
    }
}

/// How [`BinaryRunner::wait_or_kill`] ended a probe.
enum Waited {
    /// The probe ended on its own; `None` when waiting on it failed.
    Ended(Option<ExitStatus>),
    /// The runner killed the probe at its deadline.
    Killed,
}

/// How long the output reads get, once the probe has ended, to reach the end
/// of what the probe wrote. On Unix the group is dead by then, so only a
/// process that left the group can hold a pipe open. On Linux anc reaps it
/// with the group; where anc is no subreaper, as on macOS, it can hold the
/// pipe for as long as it runs. Windows has no group kill, so any process
/// the probe started can still hold a pipe. Either way the run takes what
/// was read by this deadline.
const READ_GRACE: Duration = Duration::from_millis(500);

/// One of a probe's pipes, read on its own thread into a buffer the run can
/// take before the pipe ends.
struct OutputReader {
    read: Arc<Mutex<Vec<u8>>>,
    ended: mpsc::Receiver<std::thread::Result<()>>,
}

impl OutputReader {
    /// Read `handle` until it ends or `cap` bytes have been read, then drop
    /// it.
    fn spawn(handle: Option<impl std::io::Read + Send + 'static>, cap: usize) -> Self {
        let read = Arc::new(Mutex::new(Vec::new()));
        let (end, ended) = mpsc::channel();
        let into = Arc::clone(&read);
        std::thread::spawn(move || {
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read_into(handle, cap, &into)
            }));
            let _ = end.send(read);
        });
        Self { read, ended }
    }

    /// What was read when the reader stopped, or at `deadline` if it has
    /// not. A reader still running is left to its pipe, and one that panicked
    /// raises its panic here rather than reading as short output.
    fn take(self, deadline: Instant) -> Vec<u8> {
        let ended = self
            .ended
            .recv_timeout(deadline.saturating_duration_since(Instant::now()));
        if let Ok(read) = ended {
            crate::panics::raise(read);
        }
        std::mem::take(&mut *self.read.lock().expect("mutex poisoned"))
    }
}

/// Read from an optional handle into `out` until it ends or `out` holds
/// `cap` bytes.
fn read_into(handle: Option<impl std::io::Read>, cap: usize, out: &Mutex<Vec<u8>>) {
    let Some(mut h) = handle else {
        return;
    };
    let mut chunk = [0u8; 8192];
    loop {
        let room = cap.saturating_sub(out.lock().expect("mutex poisoned").len());
        if room == 0 {
            return;
        }
        let want = room.min(chunk.len());
        match h.read(&mut chunk[..want]) {
            Ok(0) => return,
            Ok(n) => out
                .lock()
                .expect("mutex poisoned")
                .extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// Output read with a cap of MAX_OUTPUT_BYTES + 1, as `(content, truncated)`:
/// the extra byte shows the stream ran past MAX_OUTPUT_BYTES.
fn capped_text(mut buf: Vec<u8>) -> (String, bool) {
    let truncated = buf.len() > MAX_OUTPUT_BYTES;
    if truncated {
        buf.truncate(MAX_OUTPUT_BYTES);
        let mut s = String::from_utf8_lossy(&buf).into_owned();
        s.push_str("\n[output truncated at 1MB]");
        (s, true)
    } else {
        (String::from_utf8_lossy(&buf).into_owned(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PanickingRead;

    impl std::io::Read for PanickingRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("reader bug")
        }
    }

    #[test]
    fn a_reader_that_panics_raises_its_panic_rather_than_reading_short() {
        let reader = OutputReader::spawn(Some(PanickingRead), 16);
        let deadline = Instant::now() + Duration::from_secs(5);
        let caught =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.take(deadline)));
        let payload = caught.expect_err("the panic reaches the caller");
        assert_eq!(crate::panics::panic_message(&*payload), "reader bug");
    }

    fn read_capped(handle: Option<impl std::io::Read>) -> (String, bool) {
        let out = Mutex::new(Vec::new());
        read_into(handle, MAX_OUTPUT_BYTES + 1, &out);
        capped_text(out.into_inner().expect("mutex poisoned"))
    }

    #[test]
    fn happy_path_echo() {
        let runner = BinaryRunner::new("/bin/echo".into(), Duration::from_secs(5))
            .expect("echo should exist");
        let result = runner.run(&["hello"], &[]);
        assert_eq!(result.status, RunStatus::Ok);
        assert_eq!(result.exit_code, Some(0));
        assert!(result.stdout.contains("hello"));
    }

    #[test]
    fn non_zero_exit() {
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run(&["-c", "exit 42"], &[]);
        assert_eq!(result.status, RunStatus::Ok);
        assert_eq!(result.exit_code, Some(42));
    }

    #[test]
    fn probes_run_in_a_fixed_terminal_environment() {
        // A probe's verdict must not depend on the terminal the operator
        // happened to run `anc` from, so the values the child sees are the
        // audit's, not the caller's.
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run(
            &[
                "-c",
                r#"echo "TERM=$TERM COLUMNS=$COLUMNS PAGER=$PAGER NO_COLOR=$NO_COLOR""#,
            ],
            &[],
        );
        assert_eq!(
            result.stdout.trim(),
            "TERM=dumb COLUMNS=80 PAGER=cat NO_COLOR=1"
        );
    }

    #[test]
    fn a_caller_override_still_wins_over_the_fixed_environment() {
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run(
            &["-c", r#"echo "TERM=$TERM""#],
            &[("TERM", "xterm-256color")],
        );
        assert_eq!(result.stdout.trim(), "TERM=xterm-256color");
    }

    #[test]
    fn a_partial_read_uses_the_same_fixed_environment() {
        // `run_partial` is a second spawn site, so it has to agree with the
        // first or a SIGPIPE probe would wrap differently from every other.
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run_partial(&["-c", r#"echo "TERM=$TERM COLUMNS=$COLUMNS""#], 64);
        assert!(
            result.stdout.starts_with("TERM=dumb COLUMNS=80"),
            "got {:?}",
            result.stdout
        );
    }

    #[test]
    fn cached_result() {
        let runner = BinaryRunner::new("/bin/echo".into(), Duration::from_secs(5))
            .expect("echo should exist");
        let r1 = runner.run(&["cache_test"], &[]);
        let r2 = runner.run(&["cache_test"], &[]);
        assert_eq!(r1.stdout, r2.stdout);
        assert_eq!(r1.exit_code, r2.exit_code);
        assert_eq!(r1.status, r2.status);
    }

    #[test]
    fn cached_returns_only_earlier_runs() {
        let runner = BinaryRunner::new("/bin/echo".into(), Duration::from_secs(5))
            .expect("echo should exist");
        assert!(runner.cached(&["hello"], &[]).is_none());
        let ran = runner.run(&["hello"], &[]);
        let cached = runner
            .cached(&["hello"], &[])
            .expect("run result is cached");
        assert_eq!(cached.stdout, ran.stdout);
        assert!(runner.cached(&["hello"], &[("A", "1")]).is_none());
    }

    #[test]
    fn empty_output() {
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run(&["-c", "true"], &[]);
        assert_eq!(result.status, RunStatus::Ok);
        assert!(result.stdout.is_empty());
    }

    #[test]
    fn partial_read() {
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        // Generate a long output, read only 5 bytes.
        let result = runner.run_partial(&["-c", "echo 'abcdefghijklmnopqrstuvwxyz'"], 5);
        assert_eq!(result.stdout.len(), 5);
        assert_eq!(&result.stdout, "abcde");
    }

    #[test]
    fn nonexistent_binary() {
        let err = BinaryRunner::new("/nonexistent/binary/xyz".into(), Duration::from_secs(5));
        assert!(err.is_err());
    }

    #[test]
    fn env_overrides_applied() {
        let runner =
            BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh should exist");
        let result = runner.run(&["-c", "echo $MY_TEST_VAR"], &[("MY_TEST_VAR", "42")]);
        assert_eq!(result.status, RunStatus::Ok);
        assert!(result.stdout.contains("42"));
    }

    /// The timeout must cut the child off at the deadline every time, not wait
    /// for it to exit. A run that outlives the deadline by seconds means the
    /// kill never reached the child.
    #[test]
    fn timeout_bounds_every_run_near_the_deadline() {
        let runner = BinaryRunner::new("/bin/sleep".into(), Duration::from_millis(20))
            .expect("sleep should exist");
        for attempt in 0..200 {
            let start = std::time::Instant::now();
            let result = runner.spawn_and_wait(&["3"], &[]);
            let elapsed = start.elapsed();
            assert_eq!(result.status, RunStatus::Timeout, "attempt {attempt}");
            assert!(
                elapsed < Duration::from_secs(1),
                "attempt {attempt}: a 20 ms timeout took {elapsed:?}, so the child ran to completion"
            );
        }
    }

    #[test]
    #[ignore] // slow — spawns a sleep process
    fn timeout_kills_child() {
        let runner = BinaryRunner::new("/bin/sleep".into(), Duration::from_secs(1))
            .expect("sleep should exist");
        let result = runner.run(&["10"], &[]);
        assert_eq!(result.status, RunStatus::Timeout);
    }

    #[test]
    fn normal_output_not_truncated() {
        let runner =
            BinaryRunner::new("/bin/echo".into(), Duration::from_secs(5)).expect("echo exists");
        let result = runner.run(&["hello"], &[]);
        assert!(!result.stdout_truncated);
        assert!(!result.stderr_truncated);
    }

    #[test]
    fn read_capped_small_input() {
        let data = b"hello world";
        let (output, truncated) = read_capped(Some(&data[..]));
        assert_eq!(output, "hello world");
        assert!(!truncated);
    }

    #[test]
    fn read_capped_over_limit() {
        // Create data that exceeds MAX_OUTPUT_BYTES
        let data = vec![b'x'; MAX_OUTPUT_BYTES + 100];
        let (output, truncated) = read_capped(Some(&data[..]));
        assert!(truncated);
        assert!(output.ends_with("\n[output truncated at 1MB]"));
        // The content before the notice should be exactly MAX_OUTPUT_BYTES of 'x'
        let prefix = &output[..MAX_OUTPUT_BYTES];
        assert!(prefix.chars().all(|c| c == 'x'));
    }

    #[test]
    fn read_capped_exactly_limit_not_truncated() {
        // Exactly MAX_OUTPUT_BYTES should NOT be truncated
        let data = vec![b'y'; MAX_OUTPUT_BYTES];
        let (output, truncated) = read_capped(Some(&data[..]));
        assert!(!truncated);
        assert_eq!(output.len(), MAX_OUTPUT_BYTES);
    }

    #[test]
    fn read_capped_none_handle() {
        let (output, truncated) = read_capped(None::<&[u8]>);
        assert!(output.is_empty());
        assert!(!truncated);
    }

    /// What a probe starts must not outlive it: the tool's launcher can exit
    /// while the app it started keeps running, or hang until the timeout.
    #[cfg(unix)]
    mod containment {
        use super::*;
        use std::path::Path;
        use std::time::Instant;

        /// The pids the `probe-leftovers` fixture recorded. Each one still
        /// alive when the test ends is killed, so a failing run leaves
        /// nothing behind.
        struct Recorded(tempfile::NamedTempFile);

        impl Recorded {
            fn new() -> Self {
                Self(tempfile::NamedTempFile::new().expect("temp file"))
            }

            fn path(&self) -> &str {
                self.0.path().to_str().expect("utf-8 temp path")
            }

            fn pids(&self) -> Vec<libc::pid_t> {
                std::fs::read_to_string(self.0.path())
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| line.trim().parse().ok())
                    .collect()
            }

            /// Recorded pids still alive once a killed process has had time
            /// to be reaped by whoever inherited it.
            fn survivors(&self) -> Vec<libc::pid_t> {
                let pids = self.pids();
                assert!(!pids.is_empty(), "the fixture never ran");
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    let alive: Vec<_> = pids.iter().copied().filter(|&pid| is_alive(pid)).collect();
                    if alive.is_empty() || Instant::now() >= deadline {
                        return alive;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }

        impl Drop for Recorded {
            fn drop(&mut self) {
                for pid in self.pids().into_iter().filter(|&pid| is_alive(pid)) {
                    // SAFETY: kill only sends a signal.
                    unsafe { libc::kill(pid, libc::SIGKILL) };
                }
            }
        }

        fn is_alive(pid: libc::pid_t) -> bool {
            // SAFETY: signal 0 only checks that the process exists.
            unsafe { libc::kill(pid, 0) == 0 }
        }

        fn fixture() -> PathBuf {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probe-leftovers/probe.sh")
        }

        #[test]
        fn a_probe_that_exits_takes_what_it_started_with_it() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new(fixture(), Duration::from_secs(5)).expect("fixture");
            let result = runner.run(&[], &[("ANC_TEST_PID_FILE", recorded.path())]);
            assert_eq!(result.status, RunStatus::Ok);
            assert_eq!(recorded.survivors(), Vec::<libc::pid_t>::new());
        }

        #[test]
        fn a_probe_that_times_out_takes_what_it_started_with_it() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new(fixture(), Duration::from_millis(300)).expect("fixture");
            let result = runner.run(
                &[],
                &[
                    ("ANC_TEST_PID_FILE", recorded.path()),
                    ("ANC_TEST_PROBE_HANG", "1"),
                ],
            );
            assert_eq!(result.status, RunStatus::Timeout);
            assert_eq!(recorded.survivors(), Vec::<libc::pid_t>::new());
        }

        #[test]
        fn a_partial_read_takes_what_the_probe_started_with_it() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh");
            let script = format!(
                "ANC_TEST_PID_FILE='{}' exec '{}'",
                recorded.path(),
                fixture().display()
            );
            let result = runner.run_partial(&["-c", &script], 4);
            assert_eq!(result.stdout, "prob");
            assert_eq!(recorded.survivors(), Vec::<libc::pid_t>::new());
        }

        /// A probe that writes nothing after the read gets no SIGPIPE, so the
        /// partial read ends it at the timeout.
        #[test]
        fn a_partial_read_ends_a_probe_that_stops_writing() {
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(1)).expect("sh");
            let start = Instant::now();
            let result = runner.run_partial(&["-c", "echo abcdefgh; exec sleep 20"], 4);
            let elapsed = start.elapsed();
            assert_eq!(result.stdout, "abcd");
            assert!(
                elapsed < Duration::from_secs(3),
                "the partial read waited out the probe: {elapsed:?}"
            );
            assert_eq!(result.status, RunStatus::Timeout);
        }

        /// A probe that writes less than the read asks for and keeps its
        /// output open still ends at the timeout.
        #[test]
        fn a_partial_read_ends_a_probe_that_writes_less_than_it_reads() {
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(1)).expect("sh");
            let start = Instant::now();
            let result = runner.run_partial(&["-c", "printf ab; exec sleep 20"], 16);
            let elapsed = start.elapsed();
            assert!(
                elapsed < Duration::from_secs(3),
                "the partial read waited out the probe: {elapsed:?}"
            );
            assert_eq!(result.stdout, "ab");
            assert_eq!(result.status, RunStatus::Timeout);
        }

        #[test]
        fn a_partial_read_reports_a_crash() {
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh");
            let result = runner.run_partial(&["-c", "echo abcdefgh; kill -SEGV $$"], 4);
            assert_eq!(
                result.status,
                RunStatus::Crash {
                    signal: libc::SIGSEGV
                }
            );
        }

        /// A leftover that holds the probe's output pipes keeps the reads
        /// open, so it has to die before the runner waits on them.
        #[test]
        fn a_leftover_holding_the_output_does_not_hold_the_probe() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh");
            let script = format!("sleep 20 & echo \"$!\" >> '{}'; echo done", recorded.path());
            let start = Instant::now();
            let result = runner.run(&["-c", &script], &[]);
            let elapsed = start.elapsed();
            assert_eq!(result.stdout.trim(), "done");
            assert!(
                elapsed < Duration::from_secs(3),
                "the probe returned only after its leftover exited: {elapsed:?}"
            );
            assert_eq!(recorded.survivors(), Vec::<libc::pid_t>::new());
        }

        /// A shell command that forks a child which calls `setsid`, records
        /// its pid, and sleeps holding the probe's output. The command ends
        /// only once the child has left the probe's group.
        fn detach_holding_output(recorded: &Recorded) -> String {
            format!(
                "perl -MPOSIX -e 'pipe(my $r, my $w) or die; my $pid = fork() // die; \
                 if ($pid == 0) {{ close $r; POSIX::setsid() or die; close $w; sleep 20; exit 0 }} \
                 close $w; <$r>; open(my $p, q{{>>}}, q{{{}}}) or die; print $p \"$pid\\n\"; close $p;'",
                recorded.path()
            )
        }

        /// Where anc is no subreaper, as on macOS, nothing ends a leftover
        /// that left the probe's group, so the reads stop waiting on the
        /// pipes it holds. Unit tests never make anc a subreaper, so this
        /// runs that path on Linux too.
        #[test]
        fn a_detached_leftover_holding_the_output_does_not_hold_the_probe() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh");
            let script = format!("{}; echo done", detach_holding_output(&recorded));
            let start = Instant::now();
            let result = runner.run(&["-c", &script], &[]);
            let elapsed = start.elapsed();
            assert_eq!(recorded.pids().len(), 1, "the leftover never detached");
            assert_eq!(result.stdout.trim(), "done");
            assert!(
                elapsed < Duration::from_secs(3),
                "the probe returned only after its detached leftover exited: {elapsed:?}"
            );
        }

        #[test]
        fn a_detached_leftover_holding_the_output_does_not_hold_a_partial_read() {
            let recorded = Recorded::new();
            let runner = BinaryRunner::new("/bin/sh".into(), Duration::from_secs(5)).expect("sh");
            let script = format!("{}; echo abcdefgh", detach_holding_output(&recorded));
            let start = Instant::now();
            let result = runner.run_partial(&["-c", &script], 4);
            let elapsed = start.elapsed();
            assert_eq!(recorded.pids().len(), 1, "the leftover never detached");
            assert_eq!(result.stdout, "abcd");
            assert!(
                elapsed < Duration::from_secs(3),
                "the partial read returned only after its detached leftover exited: {elapsed:?}"
            );
        }
    }
}
