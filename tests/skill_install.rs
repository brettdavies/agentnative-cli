//! Integration tests for `anc skill install` and `anc skill update`. Spawns
//! the real binary and introspects stdout, stderr, and the exit code. The
//! installs read their record and archive from a loopback server that
//! `ANC_SKILL_RECORD_URL` points at, a seam only debug builds read.

mod common;

#[path = "../build_support/skill_hosts.rs"]
mod skill_hosts;

use assert_cmd::Command;
use serde_json::Value;

use std::path::{Path, PathBuf};

/// Every `reason` an envelope from `anc skill install|update` may carry.
const CLOSED_REASONS: &[&str] = &[
    "home-not-set",
    "destination-not-empty",
    "destination-is-file",
    "curl-not-found",
    "record-unreadable",
    "record-invalid",
    "download-failed",
    "digest-mismatch",
    "package-invalid",
    "write-failed",
];

/// A record URL nothing listens on, so a test that reaches the record step
/// without its own server fails closed instead of reaching anc.dev.
const UNREACHABLE_RECORD: &str = "http://127.0.0.1:1/skill.json";

fn cmd() -> Command {
    let mut c = Command::cargo_bin("anc").expect("anc binary should exist");
    c.env("ANC_SKILL_RECORD_URL", UNREACHABLE_RECORD);
    for var in [
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
    ] {
        c.env_remove(var);
    }
    c.env("NO_PROXY", "127.0.0.1,localhost");
    c.env("no_proxy", "127.0.0.1,localhost");
    c
}

/// A clean `anc` invocation for tests that should be insensitive to the
/// host's `$HOME`. Each caller can re-`.env(…)` as needed.
fn cmd_with_home(home: &Path) -> Command {
    let mut c = cmd();
    c.env("HOME", home);
    c
}

/// Runs `command` and returns its exit code and the JSON envelope it
/// printed. An error envelope's `reason` must come from the closed set, and
/// it carries a `message` and a `next_step` that repeats the invocation; a
/// success carries neither.
fn run_json(command: &mut Command) -> (Option<i32>, Value) {
    let out = command.output().expect("anc spawn");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "envelope is not JSON: {e}; stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    if v["status"] == "error" {
        let reason = v["reason"].as_str().expect("an error carries a reason");
        assert!(
            CLOSED_REASONS.contains(&reason),
            "reason {reason:?} is outside the closed set"
        );
        assert!(v["message"].is_string(), "{v}");
        let step = &v["next_step"];
        assert!(
            ["retry", "report-issue", "fix-environment"]
                .contains(&step["action"].as_str().unwrap_or("")),
            "{v}"
        );
        let command = step["command"].as_str().expect("next_step.command");
        let verb = v["action"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("skill-");
        let dry_run = if v["mode"] == "dry-run" {
            " --dry-run"
        } else {
            ""
        };
        assert_eq!(
            command,
            format!(
                "anc skill {verb}{dry_run} {}",
                v["host"].as_str().unwrap_or("")
            )
        );
        assert!(
            step["docs"]
                .as_str()
                .is_some_and(|d| d.starts_with("https://")),
            "{v}"
        );
    } else {
        assert!(
            v.get("message").is_none() && v.get("next_step").is_none(),
            "{v}"
        );
    }
    (out.status.code(), v)
}

/// The entries of the skills directory beside the `claude_code` install.
fn skills_dir_entries(home: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(home.join(".claude/skills"))
        .expect("read skills dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// `HOME` with a bundle installed for `claude_code`: `SKILL.md` and a file
/// the operator added beside it. Returns the install's path.
fn installed_bundle(home: &Path) -> PathBuf {
    let dest = home.join(".claude/skills/agent-native-cli");
    std::fs::create_dir_all(&dest).expect("mkdir install");
    std::fs::write(dest.join("SKILL.md"), "# installed\n").expect("write SKILL.md");
    std::fs::write(dest.join("notes.md"), "local notes\n").expect("write notes");
    dest
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

// -------------------------------------------------------------------------
// Tests that never reach the record: the destination, `$HOME`, and the CLI
// surface are checked first.
// -------------------------------------------------------------------------

/// A dry run over a regular file at the destination reports
/// `destination-is-file` and never reads the record.
#[test]
fn dry_run_with_regular_file_at_dest_emits_destination_is_file() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dest_dir = tmp.path().join(".claude/skills");
    std::fs::create_dir_all(&dest_dir).expect("mkdir parent");
    std::fs::write(dest_dir.join("agent-native-cli"), b"not-a-dir").expect("write file");

    let (code, v) = run_json(cmd_with_home(tmp.path()).args([
        "skill",
        "install",
        "--dry-run",
        "claude_code",
        "--output",
        "json",
    ]));

    assert_eq!(code, Some(1), "expected exit 1");
    assert_eq!(v["status"], "error");
    assert_eq!(v["reason"], "destination-is-file");
    assert_eq!(v["would_succeed"], false);
    assert_eq!(v["destination_status"], "file");
    assert!(v["exit_code"].is_null(), "no download ran");
    assert!(v["url"].is_null(), "the record was not read");
}

/// A link to nothing at the destination is in the way: both verbs, live
/// and dry, report `destination-is-file` before reading the record, and say
/// it is a link to a missing target.
#[cfg(unix)]
#[test]
fn a_dangling_link_at_the_destination_is_in_the_way() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let skills = tmp.path().join(".claude/skills");
    std::fs::create_dir_all(&skills).expect("mkdir");
    let link = skills.join("agent-native-cli");
    let nowhere = tmp.path().join("nowhere");
    std::os::unix::fs::symlink(&nowhere, &link).expect("symlink");

    for verb in ["install", "update"] {
        for dry_run in [false, true] {
            let mut args = vec!["skill", verb, "claude_code", "--output", "json"];
            if dry_run {
                args.push("--dry-run");
            }
            let (code, v) = run_json(cmd_with_home(tmp.path()).args(&args));

            assert_eq!(code, Some(1), "{args:?}: {v}");
            assert_eq!(v["reason"], "destination-is-file", "{args:?}: {v}");
            assert!(v["url"].is_null(), "{args:?}: the record was read");
            let message = v["message"].as_str().expect("message");
            assert!(
                message.contains(&format!(
                    "{} is a link to {}, which does not exist",
                    link.display(),
                    nowhere.display()
                )),
                "{message}"
            );
            assert!(message.contains("move it away"), "{message}");
        }
    }
    assert_eq!(skills_dir_entries(tmp.path()), ["agent-native-cli"]);
}

#[test]
fn unknown_host_rejected_with_clap_exit_2() {
    let out = cmd()
        .args(["skill", "install", "definitely-not-a-host"])
        .output()
        .expect("anc spawn");

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("invalid value"),
        "expected clap 'invalid value' message; got {stderr:?}",
    );
    for host in ["claude_code", "codex", "cursor", "opencode"] {
        assert!(
            stderr.contains(host),
            "expected possible value {host:?} in error; got {stderr:?}",
        );
    }
}

/// `anc skill install` with no host and no `--all` is rejected with exit 2
/// by the runtime guard in `run_install_multi`.
#[test]
fn missing_host_rejected_with_exit_2() {
    let out = cmd()
        .args(["skill", "install"])
        .output()
        .expect("anc spawn");

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("missing target host") && stderr.contains("--all"),
        "expected missing-host runtime guard message; got {stderr:?}",
    );
}

/// A live install over a populated destination stops before any download.
#[test]
fn live_install_on_populated_dest_downloads_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dest = tmp.path().join(".claude/skills/agent-native-cli");
    std::fs::create_dir_all(&dest).expect("mkdir dest");
    std::fs::write(dest.join("placeholder"), b"x").expect("populate dest");

    let (code, v) = run_json(cmd_with_home(tmp.path()).args([
        "skill",
        "install",
        "claude_code",
        "--output",
        "json",
    ]));

    assert_eq!(code, Some(1));
    assert_eq!(v["status"], "error");
    assert_eq!(v["reason"], "destination-not-empty");
    assert_eq!(v["mode"], "install");
    assert_eq!(v["destination_status"], "non-empty-dir");
    assert!(v["exit_code"].is_null(), "no download ran");
    assert!(
        v["would_succeed"].is_null(),
        "would_succeed is dry-run-only"
    );
}

#[test]
fn home_unset_emits_home_not_set_envelope() {
    let (code, v) = run_json(cmd().env_remove("HOME").args([
        "skill",
        "install",
        "claude_code",
        "--output",
        "json",
    ]));

    assert_eq!(code, Some(1));
    assert_eq!(v["status"], "error");
    assert_eq!(v["reason"], "home-not-set");
    assert_eq!(v["command"], "anc skill install claude_code");
    assert!(
        v["destination"].as_str().unwrap().starts_with('~'),
        "MissingHome surfaces the unexpanded template in destination",
    );
    assert_eq!(v["destination_status"], "absent");
}

/// Bare `anc skill` prints help and exits 2, so a probe that spawns it with
/// no arguments never runs an install.
#[test]
fn arg_required_else_help_unaffected_by_skill_subcommand() {
    let out = cmd().arg("skill").output().expect("anc spawn");
    assert_eq!(
        out.status.code(),
        Some(2),
        "bare `anc skill` must exit with code 2 (clap missing-subcommand)",
    );
    let stderr = String::from_utf8(out.stderr).unwrap_or_default();
    let stdout = String::from_utf8(out.stdout).unwrap_or_default();
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("Usage:"),
        "expected help text mentioning Usage; got stdout={stdout:?} stderr={stderr:?}",
    );
}

/// The help describes the download install: the manual route is the
/// verifying install on the site, and an update replaces the directory.
#[test]
fn help_describes_the_download_install() {
    let install = cmd()
        .args(["skill", "install", "--help"])
        .output()
        .expect("anc spawn");
    let install = String::from_utf8_lossy(&install.stdout).into_owned();
    assert!(install.contains("https://anc.dev/skill"), "{install}");
    assert!(!install.contains("git clone"), "{install}");
    assert!(!install.contains("git command"), "{install}");

    let update = cmd()
        .args(["skill", "update", "--help"])
        .output()
        .expect("anc spawn");
    let update = String::from_utf8_lossy(&update.stdout).into_owned();
    assert!(
        update.contains("replaces the install directory, so local edits there are lost"),
        "{update}"
    );

    let skill = cmd().args(["skill", "--help"]).output().expect("anc spawn");
    let skill = String::from_utf8_lossy(&skill.stdout).into_owned();
    assert!(!skill.contains("git"), "{skill}");
}

/// The `HOST` help names hosts only in clap's possible values, which come
/// from the compiled host map, so no hand-written list can fall behind it.
#[test]
fn host_help_names_hosts_only_in_the_possible_values() {
    for verb in ["install", "update"] {
        let out = cmd()
            .args(["skill", verb, "--help"])
            .output()
            .expect("anc spawn");
        let help = String::from_utf8_lossy(&out.stdout).into_owned();
        let possible = format!(
            "[possible values: {}]",
            agentnative::skill_install::KNOWN_HOSTS.join(", ")
        );
        for &host in agentnative::skill_install::KNOWN_HOSTS {
            let lines: Vec<&str> = help.lines().filter(|l| l.contains(host)).collect();
            assert_eq!(lines.len(), 1, "{verb} {host}: {lines:?}");
            assert_eq!(lines[0].trim(), possible, "{verb} {host}");
        }
    }
}

/// P4's exit-code shape for the envelope errors that need no server.
#[test]
fn exit_codes_match_p4_convention() {
    struct Case {
        name: &'static str,
        setup: Box<dyn FnOnce(&Path) -> Command>,
        expected_reason: &'static str,
    }

    let cases: Vec<Case> = vec![
        Case {
            name: "DestNotEmpty",
            setup: Box::new(|home: &Path| {
                let dest = home.join(".claude/skills/agent-native-cli");
                std::fs::create_dir_all(&dest).expect("mkdir");
                std::fs::write(dest.join("x"), b"y").expect("populate");
                let mut c = cmd_with_home(home);
                c.args(["skill", "install", "claude_code", "--output", "json"]);
                c
            }),
            expected_reason: "destination-not-empty",
        },
        Case {
            name: "DestIsFile",
            setup: Box::new(|home: &Path| {
                let parent = home.join(".claude/skills");
                std::fs::create_dir_all(&parent).expect("mkdir parent");
                std::fs::write(parent.join("agent-native-cli"), b"not-a-dir").expect("write file");
                let mut c = cmd_with_home(home);
                c.args(["skill", "install", "claude_code", "--output", "json"]);
                c
            }),
            expected_reason: "destination-is-file",
        },
        Case {
            name: "MissingHome",
            setup: Box::new(|_home: &Path| {
                let mut c = cmd();
                c.env_remove("HOME");
                c.args(["skill", "install", "claude_code", "--output", "json"]);
                c
            }),
            expected_reason: "home-not-set",
        },
        #[cfg(unix)]
        Case {
            name: "CurlNotFound",
            setup: Box::new(|home: &Path| {
                let mut c = cmd_with_home(home);
                c.env("PATH", home.to_str().expect("utf-8"));
                c.args(["skill", "install", "claude_code", "--output", "json"]);
                c
            }),
            expected_reason: "curl-not-found",
        },
    ];

    for case in cases {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut command = (case.setup)(tmp.path());
        let (code, v) = run_json(&mut command);
        assert_eq!(code, Some(1), "{}: expected exit 1", case.name);
        assert_eq!(
            v["reason"], case.expected_reason,
            "{}: reason mismatch",
            case.name
        );
    }
}

/// `curl` missing from `PATH` is its own reason, and no process ran, so the
/// envelope carries no `exit_code`.
#[cfg(unix)]
#[test]
fn curl_not_on_path_emits_curl_not_found_envelope() {
    let tmp = tempfile::tempdir().expect("tempdir");
    for extra in [&["--dry-run"][..], &[][..]] {
        let (code, v) = run_json(
            cmd_with_home(tmp.path())
                .env("PATH", tmp.path().to_str().expect("utf-8"))
                .args(["skill", "install", "claude_code", "--output", "json"])
                .args(extra),
        );
        assert_eq!(code, Some(1));
        assert_eq!(v["reason"], "curl-not-found");
        assert!(v["exit_code"].is_null(), "curl never ran");
        if !extra.is_empty() {
            assert_eq!(v["would_succeed"], false);
        }
    }
    assert!(!tmp.path().join(".claude").exists(), "nothing was written");
}

/// A text-mode dry run that fails prints nothing on stdout, so
/// `eval $(anc skill install --dry-run <host>)` runs nothing, and its
/// `error:` line goes to stderr.
#[test]
fn a_failed_text_dry_run_prints_nothing_on_stdout() {
    let home = tempfile::tempdir().expect("tempdir");

    let out = cmd_with_home(home.path())
        .args(["skill", "install", "--dry-run", "claude_code"])
        .output()
        .expect("anc spawn");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "", "{stderr}");
    assert!(stderr.contains("error: record-unreadable: "), "{stderr}");
}

/// A destination that cannot be read is an `app-error` on stderr that names
/// the host and the path, and whose `next_step.command` is the failed host's
/// `anc skill` command, with `--dry-run` on a dry run and no `--output` or
/// `--all`, for one host and under `--all` alike.
#[cfg(unix)]
#[test]
fn an_unreadable_destination_names_the_hosts_command() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().expect("tempdir");
    let dest = home.path().join(".claude/skills/agent-native-cli");
    std::fs::create_dir_all(&dest).expect("mkdir");
    let resolved = std::fs::canonicalize(&dest).expect("canonicalize");
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read_dir(&dest).is_ok() {
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        eprintln!("skipped: an unreadable directory is readable for this user");
        return;
    }
    let mut seen = Vec::new();
    for verb in ["install", "update"] {
        for dry_run in [false, true] {
            for target in ["claude_code", "--all"] {
                let mut args = vec!["skill", verb, target, "--output", "json"];
                if dry_run {
                    args.push("--dry-run");
                }
                let out = cmd_with_home(home.path())
                    .args(&args)
                    .output()
                    .expect("anc spawn");
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
                let errors: Vec<Value> = stderr
                    .lines()
                    .filter(|l| l.starts_with('{'))
                    .map(|l| serde_json::from_str(l).expect("envelope"))
                    .collect();
                assert_eq!(errors.len(), 1, "{args:?}: {stderr}");
                let step = &errors[0]["next_step"];
                assert_eq!(errors[0]["error"], "app-error", "{args:?}");
                assert_eq!(errors[0]["host"], "claude_code", "{args:?}");
                assert_eq!(
                    errors[0]["path"],
                    resolved.display().to_string(),
                    "{args:?}"
                );
                let flag = if dry_run { " --dry-run" } else { "" };
                assert_eq!(
                    step["command"],
                    format!("anc skill {verb}{flag} claude_code"),
                    "{args:?}"
                );
                seen.push(step["action"].clone());
            }
        }
    }
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert!(seen.iter().all(|a| a == "fix-environment"), "{seen:?}");
}

/// Runs `anc` with `args` while `dest`, a destination under `HOME`, is
/// unreadable, and returns its output beside the destination as `anc`
/// resolves it, or `None` when this user can read the directory anyway.
#[cfg(unix)]
fn run_with_an_unreadable_destination(
    dest: &str,
    args: &[&str],
) -> Option<(std::process::Output, String)> {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().expect("tempdir");
    let dest = home.path().join(dest);
    std::fs::create_dir_all(&dest).expect("mkdir");
    let resolved = std::fs::canonicalize(&dest).expect("canonicalize");
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let readable = std::fs::read_dir(&dest).is_ok();
    let out = cmd_with_home(home.path())
        .args(args)
        .output()
        .expect("anc spawn");
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    if readable {
        eprintln!("skipped: an unreadable directory is readable for this user");
        return None;
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    Some((out, resolved.display().to_string()))
}

/// Runs `anc skill install <target> --output json` with `dest` unreadable,
/// and returns the one `app-error` envelope on stderr beside the destination
/// as `anc` resolves it, or `None` when this user can read the directory
/// anyway.
#[cfg(unix)]
fn app_error_at_an_unreadable_destination(dest: &str, target: &str) -> Option<(Value, String)> {
    let args = ["skill", "install", target, "--output", "json"];
    let (out, dest) = run_with_an_unreadable_destination(dest, &args)?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let errors: Vec<Value> = stderr
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str(l).expect("envelope"))
        .collect();
    assert_eq!(errors.len(), 1, "{stderr}");
    assert_eq!(errors[0]["error"], "app-error", "{stderr}");
    Some((errors[0].clone(), dest))
}

/// An `app-error` at one host names that host and the path it could not
/// read, and its message ends with what to do.
#[cfg(unix)]
#[test]
fn an_app_error_names_its_host_and_path() {
    let Some((envelope, dest)) =
        app_error_at_an_unreadable_destination(".claude/skills/agent-native-cli", "claude_code")
    else {
        return;
    };
    assert_eq!(envelope["host"], "claude_code", "{envelope}");
    assert_eq!(envelope["path"], dest.as_str(), "{envelope}");
    let message = envelope["message"].as_str().expect("message");
    assert!(message.ends_with("run the command again"), "{envelope}");
}

/// Under `--all`, the `app-error` names the host whose destination failed,
/// so an agent can tell it from the hosts that ran. The failing host is not
/// the first one `--all` runs.
#[cfg(unix)]
#[test]
fn an_app_error_under_all_names_its_host_and_path() {
    let Some((envelope, dest)) =
        app_error_at_an_unreadable_destination(".codex/skills/agent-native-cli", "--all")
    else {
        return;
    };
    assert_eq!(envelope["host"], "codex", "{envelope}");
    assert_eq!(envelope["path"], dest.as_str(), "{envelope}");
}

/// In text mode, the `error:` line for an `app-error` names the host after
/// `error:` when the run covers several hosts, and is unchanged for one host.
#[cfg(unix)]
#[test]
fn an_app_error_text_line_names_its_host_under_all() {
    let line = |dest: &str, target: &str| {
        let (out, _) = run_with_an_unreadable_destination(dest, &["skill", "install", target])?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let errors: Vec<String> = stderr
            .lines()
            .filter(|l| l.starts_with("error: "))
            .map(str::to_string)
            .collect();
        assert_eq!(errors.len(), 1, "{stderr}");
        Some(errors[0].clone())
    };
    let all = line(".codex/skills/agent-native-cli", "--all");
    let one = line(".claude/skills/agent-native-cli", "claude_code");
    let (Some(all), Some(one)) = (all, one) else {
        return;
    };
    assert!(
        all.starts_with("error: codex: could not read the destination "),
        "{all}"
    );
    assert!(
        one.starts_with("error: could not read the destination "),
        "{one}"
    );
}

/// An update does not remove an install that is a link to a directory
/// elsewhere: it stops at the populated destination, as an install does.
#[cfg(unix)]
#[test]
fn update_leaves_a_symlinked_install_in_place() {
    let home = tempfile::tempdir().expect("tempdir");
    let checkout = tempfile::tempdir().expect("tempdir");
    std::fs::write(checkout.path().join("SKILL.md"), "# linked\n").expect("write SKILL.md");
    let skills = home.path().join(".claude/skills");
    std::fs::create_dir_all(&skills).expect("mkdir skills");
    let link = skills.join("agent-native-cli");
    std::os::unix::fs::symlink(checkout.path(), &link).expect("symlink");

    let (code, v) = run_json(cmd_with_home(home.path()).args([
        "skill",
        "update",
        "claude_code",
        "--output",
        "json",
    ]));

    assert_eq!(code, Some(1));
    assert_eq!(v["reason"], "destination-not-empty");
    assert!(
        std::fs::symlink_metadata(&link)
            .expect("the link exists")
            .file_type()
            .is_symlink(),
        "the update replaced the link"
    );
    assert_eq!(
        read(&checkout.path().join("SKILL.md")).as_deref(),
        Some("# linked\n")
    );
}

/// The live install against anc.dev, for vetting a release. It clears the
/// record override the other tests set.
#[test]
#[ignore = "network: installs the package anc.dev serves"]
fn live_install_downloads_the_published_package() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (code, v) = run_json(
        cmd_with_home(tmp.path())
            .env_remove("ANC_SKILL_RECORD_URL")
            .args(["skill", "install", "claude_code", "--output", "json"]),
    );

    assert_eq!(code, Some(0), "live install failed: {v}");
    let dest = tmp.path().join(".claude/skills/agent-native-cli");
    assert!(dest.join("SKILL.md").is_file(), "no SKILL.md at {dest:?}");
    assert!(!dest.join(".git").exists(), "the package carries no .git");
}

// -------------------------------------------------------------------------
// The host map `build.rs` renders from the vendored record: the same checks
// the site's builder makes, so both refuse the same inputs.
// -------------------------------------------------------------------------
mod host_map {
    use super::skill_hosts::{parse_hosts, render};
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../src/skill_install/skill.json"))
            .expect("fixture is valid JSON")
    }

    fn refused(edit: impl FnOnce(&mut Value)) -> String {
        let mut manifest = fixture();
        edit(&mut manifest);
        parse_hosts(&manifest).expect_err("the manifest is refused")
    }

    #[test]
    fn the_vendored_record_yields_one_host_per_destination_sorted_by_key() {
        let hosts = parse_hosts(&fixture()).expect("valid");
        let keys: Vec<&str> = hosts.iter().map(|h| h.key.as_str()).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(keys, sorted);
        let claude = hosts
            .iter()
            .find(|h| h.key == "claude_code")
            .expect("claude_code");
        assert_eq!(claude.variant, "ClaudeCode");
        assert_eq!(claude.destination, "~/.claude/skills/agent-native-cli");
    }

    #[test]
    fn a_destination_without_the_skill_directory_is_refused_naming_the_key() {
        let message = refused(|m| m["destinations"]["codex"] = "~/.codex/skills/other".into());
        assert!(message.contains("destinations.\"codex\""), "{message}");
        assert!(message.contains("/agent-native-cli"), "{message}");
    }

    #[test]
    fn a_destination_outside_the_home_directory_is_refused_naming_the_key() {
        for bad in ["/opt/skills/agent-native-cli", "skills/agent-native-cli"] {
            let message = refused(|m| m["destinations"]["cursor"] = bad.into());
            assert!(
                message.contains("destinations.\"cursor\""),
                "{bad}: {message}"
            );
        }
        let message = refused(|m| m["destinations"]["cursor"] = 7.into());
        assert!(message.contains("destinations.\"cursor\""), "{message}");
    }

    #[test]
    fn a_destination_that_climbs_out_of_the_home_directory_is_refused_naming_the_key() {
        for bad in [
            "~/../x/agent-native-cli",
            "~/a/../../agent-native-cli",
            "~/./agent-native-cli",
            "~//agent-native-cli",
            "~/a//agent-native-cli",
        ] {
            let message = refused(|m| m["destinations"]["cursor"] = bad.into());
            assert!(
                message.contains("destinations.\"cursor\""),
                "{bad}: {message}"
            );
        }
    }

    #[test]
    fn a_key_the_site_builds_from_the_package_is_refused() {
        for key in ["version", "source", "install", "update", "anc_min_version"] {
            let message = refused(|m| m[key] = "x".into());
            assert!(message.contains(key), "{key}: {message}");
        }
    }

    #[test]
    fn a_missing_key_or_an_empty_destinations_map_is_refused() {
        let message = refused(|m| {
            m.as_object_mut().unwrap().remove("license");
        });
        assert!(message.contains("license"), "{message}");
        let message = refused(|m| m["destinations"] = serde_json::json!({}));
        assert!(message.contains("at least one host"), "{message}");
        let message = refused(|m| m["destinations"] = serde_json::json!([]));
        assert!(message.contains("destinations"), "{message}");
    }

    #[test]
    fn a_host_key_that_is_not_a_rust_identifier_is_refused() {
        for key in ["Claude", "1code", "a-b", ""] {
            let message = refused(|m| {
                m["destinations"][key] = "~/.x/skills/agent-native-cli".into();
            });
            assert!(
                message.contains("not a valid Rust identifier"),
                "{key:?}: {message}"
            );
        }
    }

    #[test]
    fn the_rendered_map_resolves_each_host_to_its_destination() {
        let source = render(&parse_hosts(&fixture()).expect("valid"));
        assert!(source.contains("pub fn resolve_host(host: SkillHost) -> &'static str"));
        assert!(
            source
                .contains("SkillHost::Opencode => \"~/.config/opencode/skills/agent-native-cli\",")
        );
        assert!(source.contains("SkillHost::ClaudeCode => \"claude_code\","));
    }
}

// -------------------------------------------------------------------------
// Installs against a loopback server. `ANC_SKILL_RECORD_URL` is read only in
// debug builds, so these run only there.
// -------------------------------------------------------------------------
#[cfg(debug_assertions)]
mod hosted {
    use super::*;

    use common::{RawRequest, RawResponse, Server};
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::sync::{Arc, OnceLock};

    const SKILL_MD: &[u8] =
        b"---\nname: agent-native-cli\ndescription: >-\n  A fixture.\n---\n# Skill\n";
    const ARCHIVE_PATH: &str = "/.well-known/agent-skills/agent-native-cli/0.6.1.tar.gz";

    /// The destination template the binary's host map holds for `host`.
    fn destination_template(host: &str) -> &'static str {
        agentnative::skill_install::resolve_host(
            <agentnative::skill_install::SkillHost as clap::ValueEnum>::from_str(host, false)
                .expect("known host"),
        )
    }

    // ---- archive writer -------------------------------------------------

    struct Member {
        path: String,
        typeflag: u8,
        mode: u32,
        link: String,
        data: Vec<u8>,
    }

    fn file(path: &str, data: &[u8]) -> Member {
        Member {
            path: path.into(),
            typeflag: b'0',
            mode: 0o644,
            link: String::new(),
            data: data.to_vec(),
        }
    }

    fn script(path: &str, data: &[u8]) -> Member {
        Member {
            mode: 0o755,
            ..file(path, data)
        }
    }

    fn special(path: &str, typeflag: u8, link: &str) -> Member {
        Member {
            typeflag,
            link: link.into(),
            ..file(path, b"")
        }
    }

    fn package() -> Vec<Member> {
        vec![
            file("SKILL.md", SKILL_MD),
            file("VERSION", b"0.6.1\n"),
            script("bin/check-update", b"#!/bin/sh\nexit 0\n"),
            file("references/update-check.md", b"# update\n"),
        ]
    }

    /// A package of `count` files: `SKILL.md` and `count - 1` small ones.
    fn files_in_package(count: usize) -> Vec<Member> {
        std::iter::once(file("SKILL.md", SKILL_MD))
            .chain((1..count).map(|i| file(&format!("f/{i}.md"), b"x")))
            .collect()
    }

    fn put(block: &mut [u8], at: usize, bytes: &[u8]) {
        block[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn tar(members: &[Member]) -> Vec<u8> {
        let mut out = Vec::new();
        for m in members {
            let mut h = [0u8; 512];
            put(&mut h, 0, m.path.as_bytes());
            put(&mut h, 100, format!("{:07o}\0", m.mode).as_bytes());
            put(&mut h, 108, b"0000000\0");
            put(&mut h, 116, b"0000000\0");
            put(&mut h, 124, format!("{:011o}\0", m.data.len()).as_bytes());
            put(&mut h, 136, b"00000000000\0");
            put(&mut h, 148, b"        ");
            h[156] = m.typeflag;
            put(&mut h, 157, m.link.as_bytes());
            put(&mut h, 257, b"ustar\0");
            put(&mut h, 263, b"00");
            let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
            put(&mut h, 148, format!("{sum:06o}\0 ").as_bytes());
            out.extend_from_slice(&h);
            out.extend_from_slice(&m.data);
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    fn gz(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(bytes).expect("gzip");
        enc.finish().expect("gzip finish")
    }

    fn archive(members: &[Member]) -> Vec<u8> {
        gz(&tar(members))
    }

    fn digest_of(bytes: &[u8]) -> String {
        let hex: String = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("sha256:{hex}")
    }

    // ---- server ---------------------------------------------------------

    fn good_record(origin: &str, archive: &[u8]) -> Value {
        serde_json::json!({
            "name": "agent-native-cli",
            "version": "0.6.1",
            "description": "ignored by the CLI",
            "destinations": { "claude_code": "~/.claude/skills/agent-native-cli" },
            "source": {
                "type": "archive",
                "url": format!("{origin}{ARCHIVE_PATH}"),
                "digest": digest_of(archive),
                "size": archive.len(),
                "media_type": "application/gzip",
            },
        })
    }

    /// Serves `/skill.json` (the good record after `edit`) and the archive.
    fn serve_with(archive: Vec<u8>, edit: impl Fn(&mut Value) + Send + Sync + 'static) -> Server {
        let origin: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
        let seen = Arc::clone(&origin);
        let server = common::spawn(move |req: &RawRequest| {
            let origin = seen.get().expect("origin set before the first request");
            match req.target.as_str() {
                "/skill.json" => {
                    let mut record = good_record(origin, &archive);
                    edit(&mut record);
                    RawResponse::new(
                        200,
                        &[("content-type", "application/json")],
                        record.to_string().as_bytes(),
                    )
                }
                ARCHIVE_PATH => {
                    RawResponse::new(200, &[("content-type", "application/gzip")], &archive)
                }
                _ => RawResponse::new(404, &[], b"not found"),
            }
        });
        origin
            .set(format!("http://{}", server.addr))
            .expect("origin set once");
        server
    }

    fn serve(archive: Vec<u8>) -> Server {
        serve_with(archive, |_| {})
    }

    fn record_url(server: &Server) -> String {
        server.url("/skill.json")
    }

    fn hits(server: &Server) -> Vec<String> {
        server.hits().into_iter().map(|r| r.target).collect()
    }

    fn anc(home: &Path, server: &Server) -> Command {
        let mut c = cmd_with_home(home);
        c.env("ANC_SKILL_RECORD_URL", record_url(server));
        c
    }

    fn install_json(home: &Path, server: &Server, verb: &str, host: &str) -> (Option<i32>, Value) {
        run_json(anc(home, server).args(["skill", verb, host, "--output", "json"]))
    }

    // ---- installs and updates ------------------------------------------

    /// An install lands every file of the package, with the script
    /// executable and the rest not, and leaves no staging or temp file.
    #[test]
    fn install_lands_the_package_and_leaves_nothing_else() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&package()));

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(0), "{v}");
        assert_eq!(v["status"], "success");
        assert_eq!(v["exit_code"], 0);
        assert_eq!(v["action"], "skill-install");
        assert_eq!(v["command"], "anc skill install claude_code");
        assert_eq!(v["version"], "0.6.1");
        assert_eq!(v["url"], server.url(ARCHIVE_PATH));
        assert_eq!(v["digest"], digest_of(&archive(&package())));
        let dest = home.path().join(".claude/skills/agent-native-cli");
        assert_eq!(
            std::fs::read(dest.join("SKILL.md")).expect("SKILL.md"),
            SKILL_MD
        );
        assert_eq!(
            read(&dest.join("references/update-check.md")).as_deref(),
            Some("# update\n")
        );
        assert_eq!(skills_dir_entries(home.path()), ["agent-native-cli"]);
        assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &str| {
                std::fs::metadata(dest.join(p))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777
            };
            assert_eq!(mode("bin/check-update"), 0o755);
            assert_eq!(mode("SKILL.md"), 0o644);
        }
    }

    /// A package at the file limit installs.
    #[test]
    fn a_package_of_512_files_installs() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&files_in_package(512)));

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(0), "{v}");
        assert!(
            home.path()
                .join(".claude/skills/agent-native-cli/f/511.md")
                .is_file()
        );
    }

    /// An install into an empty destination directory replaces it.
    #[test]
    fn install_into_an_empty_destination_directory_succeeds() {
        let home = tempfile::tempdir().expect("tempdir");
        let dest = home.path().join(".claude/skills/agent-native-cli");
        std::fs::create_dir_all(&dest).expect("mkdir");
        let server = serve(archive(&package()));

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(0), "{v}");
        assert_eq!(v["destination_status"], "empty-dir");
        assert_eq!(read(&dest.join("VERSION")).as_deref(), Some("0.6.1\n"));
    }

    /// An install into a link to an empty directory fills the directory the
    /// link points at, and leaves the link a link.
    #[cfg(unix)]
    #[test]
    fn install_through_a_link_to_an_empty_directory_keeps_the_link() {
        let home = tempfile::tempdir().expect("tempdir");
        let target = tempfile::tempdir().expect("tempdir");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir_all(&skills).expect("mkdir skills");
        let link = skills.join("agent-native-cli");
        std::os::unix::fs::symlink(target.path(), &link).expect("symlink");
        let server = serve(archive(&package()));

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(0), "{v}");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the link was replaced"
        );
        assert_eq!(read(&link.join("VERSION")).as_deref(), Some("0.6.1\n"));
        assert!(target.path().join("SKILL.md").is_file());
    }

    /// A HOME with none of the host directories installs for every host.
    #[test]
    fn install_succeeds_for_every_host_in_a_bare_home() {
        for &host in agentnative::skill_install::KNOWN_HOSTS {
            let home = tempfile::tempdir().expect("tempdir");
            let server = serve(archive(&package()));

            let (code, v) = install_json(home.path(), &server, "install", host);

            assert_eq!(code, Some(0), "{host}: {v}");
            let template = destination_template(host);
            let dest = home
                .path()
                .join(template.strip_prefix("~/").expect("~/ template"));
            assert_eq!(
                read(&dest.join("VERSION")).as_deref(),
                Some("0.6.1\n"),
                "{host}: {dest:?}"
            );
        }
    }

    /// An update over a git-clone install removes `.git` and every file the
    /// package does not carry, and lands the package.
    #[test]
    fn update_over_a_git_clone_install_lands_the_package() {
        let home = tempfile::tempdir().expect("tempdir");
        let dest = installed_bundle(home.path());
        std::fs::create_dir_all(dest.join(".git")).expect("mkdir .git");
        std::fs::write(dest.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write HEAD");
        let server = serve(archive(&package()));

        let (code, v) = install_json(home.path(), &server, "update", "claude_code");

        assert_eq!(code, Some(0), "{v}");
        assert_eq!(v["action"], "skill-update");
        assert_eq!(v["command"], "anc skill update claude_code");
        assert!(!dest.join(".git").exists(), "the git directory remains");
        assert!(!dest.join("notes.md").exists(), "the old files remain");
        assert!(dest.join("bin/check-update").is_file());
        assert_eq!(skills_dir_entries(home.path()), ["agent-native-cli"]);
    }

    /// An update over a hosted install lands the newer version.
    #[test]
    fn update_over_a_hosted_install_lands_the_newer_version() {
        let home = tempfile::tempdir().expect("tempdir");
        let dest = installed_bundle(home.path());
        std::fs::write(dest.join("VERSION"), "0.6.0\n").expect("write VERSION");
        let server = serve(archive(&package()));

        let (code, _) = install_json(home.path(), &server, "update", "claude_code");

        assert_eq!(code, Some(0));
        assert_eq!(read(&dest.join("VERSION")).as_deref(), Some("0.6.1\n"));
        assert_eq!(skills_dir_entries(home.path()), ["agent-native-cli"]);
    }

    /// An update reports the destination as it was found on disk, so a caller
    /// tells an update that replaces an install from one that creates it.
    #[test]
    fn update_reports_the_destination_as_found() {
        let server = serve(archive(&package()));

        let over_install = tempfile::tempdir().expect("tempdir");
        installed_bundle(over_install.path());
        let (code, live) = install_json(over_install.path(), &server, "update", "claude_code");
        assert_eq!(code, Some(0), "{live}");
        assert_eq!(live["destination_status"], "non-empty-dir", "live");

        let dry_over_install = tempfile::tempdir().expect("tempdir");
        installed_bundle(dry_over_install.path());
        let (code, dry) = run_json(anc(dry_over_install.path(), &server).args([
            "skill",
            "update",
            "claude_code",
            "--dry-run",
            "--output",
            "json",
        ]));
        assert_eq!(code, Some(0), "{dry}");
        assert_eq!(dry["destination_status"], "non-empty-dir", "dry run");

        let over_nothing = tempfile::tempdir().expect("tempdir");
        let (code, fresh) = install_json(over_nothing.path(), &server, "update", "claude_code");
        assert_eq!(code, Some(0), "{fresh}");
        assert_eq!(fresh["destination_status"], "absent", "missing destination");
    }

    /// `--all` reads the record once and downloads the archive once, and
    /// installs for every host.
    #[test]
    fn all_hosts_share_one_record_request_and_one_archive_request() {
        for verb in ["install", "update"] {
            let home = tempfile::tempdir().expect("tempdir");
            let server = serve(archive(&package()));

            let out = anc(home.path(), &server)
                .args(["skill", verb, "--all", "--output", "json"])
                .output()
                .expect("anc spawn");

            assert_eq!(out.status.code(), Some(0), "{verb}");
            assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH], "{verb}");
            for &host in agentnative::skill_install::KNOWN_HOSTS {
                let template = destination_template(host);
                let dest = home.path().join(template.strip_prefix("~/").unwrap());
                assert!(dest.join("SKILL.md").is_file(), "{verb} {host}");
            }
        }
    }

    /// Checks that an `--all` run exited 1 and printed a `write-failed`
    /// envelope for `host`, and returns that envelope.
    #[cfg(unix)]
    fn write_failed_for(out: &std::process::Output, host: &str) -> Value {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
        let envelope = serde_json::Deserializer::from_str(&stdout)
            .into_iter::<Value>()
            .map(|v| v.expect("envelope"))
            .find(|v| v["host"] == host)
            .unwrap_or_else(|| panic!("no envelope for {host}; stdout={stdout} stderr={stderr}"));
        assert_eq!(envelope["reason"], "write-failed", "{envelope}");
        assert_eq!(envelope["exit_code"], 1, "{envelope}");
        assert_eq!(
            envelope["next_step"]["action"], "fix-environment",
            "{envelope}"
        );
        envelope
    }

    /// A first host whose download file cannot be created beside its
    /// destination is `write-failed`, and the next host downloads beside its
    /// own destination: the failure is not kept for the hosts after it.
    #[cfg(unix)]
    #[test]
    fn all_hosts_go_on_past_a_download_file_that_cannot_be_created() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir_all(&skills).expect("mkdir");
        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::write(skills.join("probe"), "").is_ok();
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--all", "--output", "json"])
            .output()
            .expect("anc spawn");

        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        if writable {
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }
        let failed = write_failed_for(&out, "claude_code");
        assert_eq!(
            Path::new(failed["path"].as_str().expect("path")).parent(),
            Some(skills.as_path()),
            "{failed}"
        );
        assert!(
            home.path()
                .join(".codex/skills/agent-native-cli/SKILL.md")
                .is_file()
        );
        assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH]);
    }

    /// `curl` exit 23, a local write error, belongs to the host whose
    /// directory took the download, so the next host downloads beside its
    /// own destination. A `curl` on `PATH` ahead of the real one exits 23
    /// for any download into `~/.claude/skills`.
    #[cfg(unix)]
    #[test]
    fn all_hosts_go_on_past_a_download_curl_could_not_write() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let path = std::env::var_os("PATH").expect("PATH");
        let real = std::env::split_paths(&path)
            .map(|dir| dir.join("curl"))
            .find(|curl| curl.is_file())
            .expect("curl on PATH");
        let bin = home.path().join("bin");
        std::fs::create_dir(&bin).expect("mkdir");
        let fake = bin.join("curl");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nfor a; do case \"$a\" in */.claude/skills/*) exit 23;; esac; done\nexec '{}' \"$@\"\n",
                real.display()
            ),
        )
        .expect("write");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path)))
            .expect("join PATH");
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .env("PATH", path)
            .args(["skill", "install", "--all", "--output", "json"])
            .output()
            .expect("anc spawn");

        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{stdout}");
        let envelopes: Vec<Value> = serde_json::Deserializer::from_str(&stdout)
            .into_iter::<Value>()
            .map(|v| v.expect("envelope"))
            .collect();
        let claude = envelopes
            .iter()
            .find(|v| v["host"] == "claude_code")
            .expect("claude_code envelope");
        assert_eq!(claude["reason"], "download-failed", "{claude}");
        assert_eq!(claude["exit_code"], 23, "{claude}");
        let skills = home.path().join(".claude/skills");
        let message = claude["message"].as_str().expect("message");
        assert!(
            message.contains(&format!("in {}", skills.display())),
            "{message}"
        );
        assert!(message.ends_with("run the command again"), "{message}");
        for envelope in envelopes.iter().filter(|v| v["host"] != "claude_code") {
            assert_eq!(envelope["status"], "success", "{envelope}");
        }
        assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH]);
    }

    /// A host whose directory cannot be written ends neither the run nor the
    /// installs after it: its error is reported, the run exits 1, and the
    /// other hosts get the package.
    #[cfg(unix)]
    #[test]
    fn all_hosts_go_on_past_one_whose_directory_cannot_be_written() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let claude = home.path().join(".claude");
        std::fs::create_dir(&claude).expect("mkdir");
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::create_dir(claude.join("probe")).is_ok();
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--all", "--output", "json"])
            .output()
            .expect("anc spawn");

        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        if writable {
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }
        let failed = write_failed_for(&out, "claude_code");
        assert!(
            Path::new(failed["path"].as_str().expect("path")).starts_with(&claude),
            "{failed}"
        );
        for &host in agentnative::skill_install::KNOWN_HOSTS {
            let template = destination_template(host);
            let dest = home.path().join(template.strip_prefix("~/").unwrap());
            assert_eq!(
                dest.join("SKILL.md").is_file(),
                host != "claude_code",
                "{host}"
            );
        }
        assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH]);
    }

    /// A host after the first whose directory cannot be written is the same
    /// error as the first: it reads the package `--all` already downloaded,
    /// and still reports `write-failed` for the directory it could not create.
    #[cfg(unix)]
    #[test]
    fn all_hosts_report_an_unwritable_directory_alike_after_the_first() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let codex = home.path().join(".codex");
        std::fs::create_dir(&codex).expect("mkdir");
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::create_dir(codex.join("probe")).is_ok();
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--all", "--output", "json"])
            .output()
            .expect("anc spawn");

        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        if writable {
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }
        let failed = write_failed_for(&out, "codex");
        assert!(
            Path::new(failed["path"].as_str().expect("path")).starts_with(&codex),
            "{failed}"
        );
        assert!(
            home.path()
                .join(".claude/skills/agent-native-cli/SKILL.md")
                .is_file()
        );
    }

    /// An invalid package under `--all` is refused for every host, with one
    /// download.
    #[test]
    fn all_hosts_report_one_refused_package_per_host() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&[file("README.md", b"no skill here")]));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--all", "--output", "json"])
            .output()
            .expect("anc spawn");

        assert_eq!(out.status.code(), Some(1));
        let stdout = String::from_utf8(out.stdout).expect("utf-8");
        let reasons: Vec<Value> = serde_json::Deserializer::from_str(&stdout)
            .into_iter::<Value>()
            .map(|v| v.expect("envelope")["reason"].clone())
            .collect();
        assert_eq!(reasons.len(), agentnative::skill_install::KNOWN_HOSTS.len());
        assert!(
            reasons.iter().all(|r| r == "package-invalid"),
            "{reasons:?}"
        );
        assert_eq!(hits(&server), ["/skill.json", ARCHIVE_PATH]);
    }

    // ---- dry runs ------------------------------------------------------

    /// A dry run reads the record, prints the command, and writes nothing.
    #[test]
    fn dry_run_reads_only_the_record_and_prints_the_command() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--dry-run", "claude_code"])
            .output()
            .expect("anc spawn");

        assert_eq!(out.status.code(), Some(0));
        assert_eq!(
            String::from_utf8(out.stdout).expect("utf-8"),
            "anc skill install claude_code\n"
        );
        assert_eq!(hits(&server), ["/skill.json"]);
        assert!(!home.path().join(".claude").exists(), "a dry run wrote");
    }

    #[test]
    fn dry_run_json_envelope_carries_the_record_fields() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&package()));

        let (code, v) = run_json(anc(home.path(), &server).args([
            "skill",
            "update",
            "--dry-run",
            "claude_code",
            "--output",
            "json",
        ]));

        assert_eq!(code, Some(0));
        assert_eq!(v["action"], "skill-update");
        assert_eq!(v["mode"], "dry-run");
        assert_eq!(v["status"], "success");
        assert_eq!(v["would_succeed"], true);
        assert_eq!(v["command"], "anc skill update claude_code");
        assert_eq!(v["destination_status"], "absent");
        assert_eq!(v["url"], server.url(ARCHIVE_PATH));
        assert_eq!(v["digest"], digest_of(&archive(&package())));
        assert_eq!(v["version"], "0.6.1");
        assert!(v["exit_code"].is_null());
    }

    /// A dry run over an install reports what the update would do: replace
    /// it, with the install left alone.
    #[test]
    fn update_dry_run_over_an_install_would_succeed() {
        let home = tempfile::tempdir().expect("tempdir");
        let dest = installed_bundle(home.path());
        let server = serve(archive(&package()));

        let (code, v) = run_json(anc(home.path(), &server).args([
            "skill",
            "update",
            "claude_code",
            "--dry-run",
            "--output",
            "json",
        ]));

        assert_eq!(code, Some(0));
        assert_eq!(v["would_succeed"], true);
        assert!(v["reason"].is_null(), "reason: {}", v["reason"]);
        assert_eq!(
            read(&dest.join("SKILL.md")).as_deref(),
            Some("# installed\n")
        );
        assert_eq!(hits(&server), ["/skill.json"]);
    }

    #[test]
    fn dry_run_all_reads_the_record_once_and_downloads_nothing() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--all", "--dry-run"])
            .output()
            .expect("anc spawn");

        assert_eq!(out.status.code(), Some(0));
        let lines = String::from_utf8(out.stdout).expect("utf-8");
        assert_eq!(
            lines.lines().count(),
            agentnative::skill_install::KNOWN_HOSTS.len()
        );
        assert_eq!(hits(&server), ["/skill.json"]);
    }

    /// A dry run whose record cannot be read says the install would fail.
    #[test]
    fn dry_run_with_an_unreadable_record_would_not_succeed() {
        let home = tempfile::tempdir().expect("tempdir");

        let (code, v) = run_json(cmd_with_home(home.path()).args([
            "skill",
            "install",
            "--dry-run",
            "claude_code",
            "--output",
            "json",
        ]));

        assert_eq!(code, Some(1));
        assert_eq!(v["reason"], "record-unreadable");
        assert_eq!(v["would_succeed"], false);
        assert_eq!(v["exit_code"], 7, "curl: connection refused");
    }

    /// Runs a dry run, then the live install, for `claude_code` and returns
    /// both envelopes. The dry run must request only the record and leave
    /// `look` (a directory beside the destination) as it found it.
    #[cfg(unix)]
    fn dry_then_live(home: &Path, look: &Path) -> (Value, Value) {
        let server = serve(archive(&package()));
        let before = std::fs::read_dir(look).map(|d| d.count()).ok();
        let (code, dry) = run_json(anc(home, &server).args([
            "skill",
            "install",
            "--dry-run",
            "claude_code",
            "--output",
            "json",
        ]));
        assert_eq!(code, Some(1), "{dry}");
        assert_eq!(hits(&server), ["/skill.json"], "a dry run downloaded");
        assert_eq!(
            std::fs::read_dir(look).map(|d| d.count()).ok(),
            before,
            "a dry run wrote"
        );
        let (_, live) = install_json(home, &server, "install", "claude_code");
        (dry, live)
    }

    /// A dry run that judges the install cannot write reports `write-failed`
    /// and `would_succeed: false`, with the live run's reason and message.
    #[cfg(unix)]
    fn assert_dry_run_fails_as_live(dry: &Value, live: &Value, path: &Path) {
        assert_eq!(dry["would_succeed"], false, "{dry}");
        assert_eq!(dry["reason"], "write-failed", "{dry}");
        assert_eq!(dry["exit_code"], 1, "{dry}");
        assert_eq!(dry["path"], path.display().to_string(), "{dry}");
        assert_eq!(live["reason"], "write-failed", "{live}");
        let strip_pid = |m: &Value| {
            let m = m.as_str().expect("message").to_string();
            match m.split_once(".anc-") {
                Some((head, tail)) => {
                    let (step, rest) = tail.split_once('-').expect("step");
                    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                    format!("{head}.anc-{step}-<pid>{rest}")
                }
                None => m,
            }
        };
        assert_eq!(strip_pid(&dry["message"]), strip_pid(&live["message"]));
    }

    /// A dry run with `~/.claude` read-only, where the skills directory has
    /// to be created, names `~/.claude`.
    #[cfg(unix)]
    #[test]
    fn dry_run_reports_a_skills_directory_that_cannot_be_created() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let claude = home.path().join(".claude");
        std::fs::create_dir(&claude).expect("mkdir");
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        if std::fs::create_dir(claude.join("probe")).is_ok() {
            std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }

        let (dry, live) = dry_then_live(home.path(), &claude);

        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_dry_run_fails_as_live(&dry, &live, &claude.join("skills"));
        let message = dry["message"].as_str().unwrap();
        assert!(
            message.contains(&format!(
                "once {} is a writable directory",
                claude.display()
            )),
            "{message}"
        );
    }

    /// A dry run with the skills directory read-only names it.
    #[cfg(unix)]
    #[test]
    fn dry_run_reports_a_skills_directory_that_cannot_be_written() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir_all(&skills).expect("mkdir");
        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        if std::fs::create_dir(skills.join("probe")).is_ok() {
            std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }

        let (dry, live) = dry_then_live(home.path(), &skills);

        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_dry_run_fails_as_live(&dry, &live, &skills);
    }

    /// A dry run with a dangling link where the skills directory goes names
    /// the link. Not a permission check, so it runs for every user.
    #[cfg(unix)]
    #[test]
    fn dry_run_reports_a_dangling_link_at_the_skills_directory() {
        let home = tempfile::tempdir().expect("tempdir");
        let claude = home.path().join(".claude");
        std::fs::create_dir(&claude).expect("mkdir");
        let skills = claude.join("skills");
        std::os::unix::fs::symlink(home.path().join("nowhere"), &skills).expect("symlink");

        let (dry, live) = dry_then_live(home.path(), &claude);

        assert_dry_run_fails_as_live(&dry, &live, &skills);
    }

    /// A dry run over a link to an empty directory checks the directory the
    /// link points into, where the live run stages the package.
    #[cfg(unix)]
    #[test]
    fn dry_run_reports_where_a_link_sends_the_install() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let elsewhere = tempfile::tempdir().expect("tempdir");
        let real = elsewhere
            .path()
            .canonicalize()
            .expect("canonical")
            .join("real");
        std::fs::create_dir_all(real.join("skill")).expect("mkdir");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir_all(&skills).expect("mkdir");
        std::os::unix::fs::symlink(real.join("skill"), skills.join("agent-native-cli"))
            .expect("symlink");
        if std::fs::create_dir(real.join("probe")).is_ok() {
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).expect("chmod");
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }

        let (dry, live) = dry_then_live(home.path(), &real);

        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_dry_run_fails_as_live(&dry, &live, &real);
    }

    /// A text-mode dry run that finds a directory it cannot write in prints
    /// nothing on stdout, and its `error:` line on stderr names the
    /// directory.
    #[cfg(unix)]
    #[test]
    fn a_text_dry_run_that_cannot_write_prints_nothing_on_stdout() {
        let home = tempfile::tempdir().expect("tempdir");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir(home.path().join(".claude")).expect("mkdir");
        std::os::unix::fs::symlink(home.path().join("nowhere"), &skills).expect("symlink");
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "--dry-run", "claude_code"])
            .output()
            .expect("anc spawn");

        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "", "{stderr}");
        assert!(
            stderr.contains(&format!("error: write-failed: {}\n", skills.display())),
            "{stderr}"
        );
    }

    /// A text-mode `write-failed` line names the directory to make
    /// writable, not the destination below it.
    #[cfg(unix)]
    #[test]
    fn a_text_write_failed_line_names_the_directory_to_fix() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let claude = home.path().join(".claude");
        std::fs::create_dir(&claude).expect("mkdir");
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        if std::fs::create_dir(claude.join("probe")).is_ok() {
            std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }
        let server = serve(archive(&package()));

        let out = anc(home.path(), &server)
            .args(["skill", "install", "claude_code"])
            .output()
            .expect("anc spawn");

        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("error: write-failed: {}\n", claude.display())
        );
    }

    /// The command a dry run prints installs when evaluated.
    #[cfg(unix)]
    #[test]
    fn evaluating_the_dry_run_command_installs() {
        let home = tempfile::tempdir().expect("tempdir");
        let server = serve(archive(&package()));
        let anc_binary = PathBuf::from(cmd().get_program());
        let path = format!(
            "{}:{}",
            anc_binary.parent().expect("binary directory").display(),
            std::env::var("PATH").unwrap_or_default()
        );

        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg("eval \"$(anc skill install --dry-run claude_code)\"")
            .env("PATH", path)
            .env("HOME", home.path())
            .env("ANC_SKILL_RECORD_URL", record_url(&server))
            .env("NO_PROXY", "127.0.0.1,localhost")
            .env("no_proxy", "127.0.0.1,localhost")
            .env_remove("http_proxy")
            .env_remove("HTTP_PROXY")
            .output()
            .expect("sh");

        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dest = home.path().join(".claude/skills/agent-native-cli");
        assert_eq!(read(&dest.join("VERSION")).as_deref(), Some("0.6.1\n"));
        assert_eq!(
            hits(&server),
            ["/skill.json", "/skill.json", ARCHIVE_PATH],
            "the dry run reads the record, the install reads it and the archive"
        );
    }

    // ---- the digest and the package rules -------------------------------

    /// A digest the bytes do not match is refused for an install and for an
    /// update, with the destination untouched and nothing left beside it.
    #[test]
    fn a_digest_mismatch_leaves_the_destination_untouched() {
        let other = digest_of(b"other bytes");
        for verb in ["install", "update"] {
            let home = tempfile::tempdir().expect("tempdir");
            let existing = (verb == "update").then(|| installed_bundle(home.path()));
            let wrong = other.clone();
            let server = serve_with(archive(&package()), move |record| {
                record["source"]["digest"] = Value::String(wrong.clone());
            });

            let (code, v) = install_json(home.path(), &server, verb, "claude_code");

            assert_eq!(code, Some(1), "{verb}: {v}");
            assert_eq!(v["reason"], "digest-mismatch", "{verb}");
            assert!(v["exit_code"].is_null(), "{verb}: curl succeeded");
            assert_eq!(v["digest"], other, "{verb}: the record's digest is named");
            match existing {
                Some(dest) => {
                    assert_eq!(
                        read(&dest.join("SKILL.md")).as_deref(),
                        Some("# installed\n")
                    );
                    assert_eq!(skills_dir_entries(home.path()), ["agent-native-cli"]);
                }
                None => assert_eq!(skills_dir_entries(home.path()), Vec::<String>::new()),
            }
        }
    }

    /// An archive shorter than the record's `size` fails the length check.
    #[test]
    fn an_archive_shorter_than_its_size_is_a_digest_mismatch() {
        let home = tempfile::tempdir().expect("tempdir");
        let bytes = archive(&package());
        let claimed = bytes.len() + 10;
        let server = serve_with(bytes, move |record| {
            record["source"]["size"] = Value::from(claimed);
        });

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(1));
        assert_eq!(v["reason"], "digest-mismatch");
        assert_eq!(skills_dir_entries(home.path()), Vec::<String>::new());
    }

    /// An archive longer than the record's `size` stops at curl's limit, and
    /// is a length difference like any other.
    #[test]
    fn an_archive_longer_than_its_size_is_a_digest_mismatch() {
        let home = tempfile::tempdir().expect("tempdir");
        let bytes = archive(&package());
        let claimed = bytes.len() - 10;
        let server = serve_with(bytes, move |record| {
            record["source"]["size"] = Value::from(claimed);
        });

        let (code, v) = install_json(home.path(), &server, "install", "claude_code");

        assert_eq!(code, Some(1));
        assert_eq!(v["reason"], "digest-mismatch");
        assert!(v.get("exit_code").is_none(), "{v}");
        assert_eq!(skills_dir_entries(home.path()), Vec::<String>::new());
    }

    /// Each archive the package rules refuse is refused before any byte
    /// reaches the destination, and leaves nothing beside it.
    #[test]
    fn a_package_that_breaks_a_rule_is_refused_before_the_destination_changes() {
        let mut oversized = package();
        oversized.push(file("big.bin", &vec![0u8; 17 << 20]));
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("symlink entry", {
                let mut p = package();
                p.push(special("link", b'2', "/etc/passwd"));
                archive(&p)
            }),
            ("hard-link entry", {
                let mut p = package();
                p.push(special("link", b'1', "SKILL.md"));
                archive(&p)
            }),
            ("directory entry", {
                let mut p = package();
                p.push(special("dir", b'5', ""));
                archive(&p)
            }),
            ("extended header entry", {
                let mut p = package();
                p.push(special("pax", b'x', ""));
                archive(&p)
            }),
            ("parent segment", {
                let mut p = package();
                p.push(file("../x", b"x"));
                archive(&p)
            }),
            ("absolute path", {
                let mut p = package();
                p.push(file("/abs", b"x"));
                archive(&p)
            }),
            ("backslash path", {
                let mut p = package();
                p.push(file("a\\b", b"x"));
                archive(&p)
            }),
            ("drive prefix", {
                let mut p = package();
                p.push(file("C:x", b"x"));
                archive(&p)
            }),
            ("dot segment", {
                let mut p = package();
                p.push(file("./x", b"x"));
                archive(&p)
            }),
            ("duplicate path", {
                let mut p = package();
                p.push(file("VERSION", b"0.9.9\n"));
                archive(&p)
            }),
            ("a file under a file", {
                let mut p = package();
                p.push(file("VERSION/x", b"x"));
                archive(&p)
            }),
            ("no root SKILL.md", archive(&[file("README.md", b"x")])),
            (
                "SKILL.md only below the root",
                archive(&[file("sub/SKILL.md", SKILL_MD)]),
            ),
            (
                "another skill name",
                archive(&[file("SKILL.md", b"---\nname: other\ndescription: x\n---\n")]),
            ),
            (
                "no frontmatter",
                archive(&[file("SKILL.md", b"# no frontmatter\n")]),
            ),
            ("more than 512 files", archive(&files_in_package(513))),
            ("more than 16 MiB unpacked", archive(&oversized)),
            ("not gzip", b"plain text, not a gzip stream".to_vec()),
            ("truncated stream", {
                let bytes = archive(&package());
                bytes[..bytes.len() / 2].to_vec()
            }),
            ("tar without an end marker", {
                let mut bytes = tar(&package());
                bytes.truncate(bytes.len() - 1024 - 100);
                gz(&bytes)
            }),
        ];

        for (name, bytes) in cases {
            for verb in ["install", "update"] {
                let home = tempfile::tempdir().expect("tempdir");
                let existing = (verb == "update").then(|| installed_bundle(home.path()));
                let server = serve(bytes.clone());

                let (code, v) = install_json(home.path(), &server, verb, "claude_code");

                assert_eq!(code, Some(1), "{name} ({verb}): {v}");
                assert_eq!(v["reason"], "package-invalid", "{name} ({verb})");
                assert!(v["exit_code"].is_null(), "{name} ({verb})");
                match existing {
                    Some(dest) => {
                        assert_eq!(
                            read(&dest.join("SKILL.md")).as_deref(),
                            Some("# installed\n"),
                            "{name} ({verb})"
                        );
                        assert_eq!(
                            skills_dir_entries(home.path()),
                            ["agent-native-cli"],
                            "{name}"
                        );
                    }
                    None => assert_eq!(
                        skills_dir_entries(home.path()),
                        Vec::<String>::new(),
                        "{name} ({verb}): a file was left beside the destination"
                    ),
                }
            }
        }
    }

    // ---- the record -----------------------------------------------------

    /// A record that breaks a rule is `record-invalid`, and no archive is
    /// requested.
    #[test]
    fn a_record_that_breaks_a_rule_is_invalid_and_downloads_nothing() {
        type Edit = Box<dyn Fn(&mut Value) + Send + Sync>;
        let cases: Vec<(&str, Edit)> = vec![
            ("another name", Box::new(|r| r["name"] = "other".into())),
            (
                "a git source",
                Box::new(|r| r["source"]["type"] = "git".into()),
            ),
            (
                "no source",
                Box::new(|r| {
                    r.as_object_mut().unwrap().remove("source");
                }),
            ),
            (
                "an uppercase digest",
                Box::new(|r| {
                    let d = r["source"]["digest"]
                        .as_str()
                        .unwrap()
                        .to_uppercase()
                        .replace("SHA256:", "sha256:");
                    r["source"]["digest"] = d.into();
                }),
            ),
            (
                "a digest with no algorithm",
                Box::new(|r| {
                    let d = r["source"]["digest"]
                        .as_str()
                        .unwrap()
                        .replace("sha256:", "");
                    r["source"]["digest"] = d.into();
                }),
            ),
            (
                "a size over 16 MiB",
                Box::new(|r| r["source"]["size"] = Value::from(17u64 << 20)),
            ),
            (
                "a negative size",
                Box::new(|r| r["source"]["size"] = Value::from(-1)),
            ),
            (
                "another origin",
                Box::new(|r| r["source"]["url"] = "http://localhost:1/x.tar.gz".into()),
            ),
            (
                "a plain-http archive on a public host",
                Box::new(|r| r["source"]["url"] = "http://example.com/x.tar.gz".into()),
            ),
            (
                "a user in the archive URL",
                Box::new(|r| {
                    let url = r["source"]["url"]
                        .as_str()
                        .unwrap()
                        .replace("http://", "http://user@");
                    r["source"]["url"] = url.into();
                }),
            ),
            (
                "a relative archive URL",
                Box::new(|r| r["source"]["url"] = ARCHIVE_PATH.into()),
            ),
            (
                "a set in the archive URL",
                Box::new(|r| {
                    let url = r["source"]["url"]
                        .as_str()
                        .unwrap()
                        .replace(".tar.gz", "{a,b}.tar.gz");
                    r["source"]["url"] = url.into();
                }),
            ),
            (
                "a range in the archive URL",
                Box::new(|r| {
                    let url = r["source"]["url"]
                        .as_str()
                        .unwrap()
                        .replace(".tar.gz", "[1-3].tar.gz");
                    r["source"]["url"] = url.into();
                }),
            ),
        ];

        for (name, edit) in cases {
            let home = tempfile::tempdir().expect("tempdir");
            let server = serve_with(archive(&package()), move |record| edit(record));

            let (code, v) = install_json(home.path(), &server, "install", "claude_code");

            assert_eq!(code, Some(1), "{name}: {v}");
            assert_eq!(v["reason"], "record-invalid", "{name}");
            assert!(v["exit_code"].is_null(), "{name}");
            assert_eq!(hits(&server), ["/skill.json"], "{name}");
            assert!(!home.path().join(".claude").exists(), "{name}: wrote");
        }
    }

    /// A record body that is not JSON, or is over 1 MiB, is invalid.
    #[test]
    fn a_record_body_that_is_not_a_record_is_invalid() {
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(1 << 20));
        for (name, body) in [
            ("not JSON", "<html>hello</html>".to_string()),
            ("an array", "[1,2,3]".to_string()),
            ("over 1 MiB", big),
        ] {
            let home = tempfile::tempdir().expect("tempdir");
            let server =
                common::spawn(move |_req: &RawRequest| RawResponse::new(200, &[], body.as_bytes()));

            let (code, v) = run_json(
                cmd_with_home(home.path())
                    .env("ANC_SKILL_RECORD_URL", record_url(&server))
                    .args(["skill", "install", "claude_code", "--output", "json"]),
            );

            assert_eq!(code, Some(1), "{name}: {v}");
            assert_eq!(v["reason"], "record-invalid", "{name}");
        }
    }

    /// A record URL the override may not name is refused with no request.
    #[test]
    fn an_override_outside_the_allowed_forms_is_refused_without_a_request() {
        let server = serve(archive(&package()));
        let addr = server.addr;
        for url in [
            format!("ftp://{addr}/skill.json"),
            format!("http://{addr}@example.com/skill.json"),
            "http://example.com/skill.json".to_string(),
            format!("file:///{addr}"),
            String::new(),
        ] {
            let home = tempfile::tempdir().expect("tempdir");

            let (code, v) = run_json(
                cmd_with_home(home.path())
                    .env("ANC_SKILL_RECORD_URL", &url)
                    .args([
                        "skill",
                        "install",
                        "--dry-run",
                        "claude_code",
                        "--output",
                        "json",
                    ]),
            );

            assert_eq!(code, Some(1), "{url:?}: {v}");
            assert_eq!(v["reason"], "record-invalid", "{url:?}");
        }
        assert!(hits(&server).is_empty(), "a request reached the server");
    }

    /// curl's exit status is the envelope's `exit_code` when a fetch fails.
    #[test]
    fn a_failed_fetch_carries_curls_exit_status() {
        let home = tempfile::tempdir().expect("tempdir");

        let missing = common::spawn(|_req: &RawRequest| RawResponse::new(404, &[], b"no"));
        let (code, v) = run_json(
            cmd_with_home(home.path())
                .env("ANC_SKILL_RECORD_URL", record_url(&missing))
                .args(["skill", "install", "claude_code", "--output", "json"]),
        );
        assert_eq!(code, Some(1));
        assert_eq!(v["reason"], "record-unreadable");
        assert_eq!(v["exit_code"], 22, "curl: HTTP error status");

        let server = serve(archive(&package()));
        let moved = common::spawn(|_req: &RawRequest| {
            RawResponse::new(302, &[("location", "/elsewhere")], b"")
        });
        let (_, v) = run_json(
            cmd_with_home(home.path())
                .env("ANC_SKILL_RECORD_URL", record_url(&moved))
                .args(["skill", "install", "claude_code", "--output", "json"]),
        );
        assert_eq!(
            v["reason"], "record-unreadable",
            "a redirect is not followed"
        );
        assert_eq!(v["exit_code"], 47, "curl: no redirects allowed");
        assert_eq!(hits(&moved), ["/skill.json"]);
        assert!(hits(&server).is_empty());
    }

    /// A failed request names the URL it asked for on stderr, because
    /// `curl`'s own line does not.
    #[test]
    fn a_failed_request_names_its_url_on_stderr() {
        let home = tempfile::tempdir().expect("tempdir");
        let missing = common::spawn(|_req: &RawRequest| RawResponse::new(404, &[], b"no"));
        let out = cmd_with_home(home.path())
            .env("ANC_SKILL_RECORD_URL", record_url(&missing))
            .args(["skill", "install", "claude_code"])
            .output()
            .expect("anc spawn");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(&format!(
                "anc: record-unreadable: curl exit 22 reading {}",
                record_url(&missing)
            )),
            "stderr: {stderr}"
        );

        let bytes = archive(&package());
        let record = Arc::new(OnceLock::<String>::new());
        let seen = Arc::clone(&record);
        let server = common::spawn(move |req: &RawRequest| {
            if req.target == "/skill.json" {
                let origin = seen.get().expect("origin");
                RawResponse::new(200, &[], good_record(origin, &bytes).to_string().as_bytes())
            } else {
                RawResponse::new(404, &[], b"")
            }
        });
        record.set(format!("http://{}", server.addr)).expect("set");
        let out = anc(home.path(), &server)
            .args(["skill", "install", "claude_code"])
            .output()
            .expect("anc spawn");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(&format!(
                "anc: download-failed: curl exit 22 reading http://{}{ARCHIVE_PATH}",
                server.addr
            )),
            "stderr: {stderr}"
        );
    }

    /// An archive request that fails is `download-failed` with curl's status.
    #[test]
    fn a_failed_archive_download_carries_curls_exit_status() {
        for (status, headers, expected) in [
            (404u16, vec![], 22),
            (302, vec![("location", "/elsewhere")], 47),
        ] {
            let home = tempfile::tempdir().expect("tempdir");
            let bytes = archive(&package());
            let record = Arc::new(OnceLock::<String>::new());
            let seen = Arc::clone(&record);
            let server = common::spawn(move |req: &RawRequest| {
                if req.target == "/skill.json" {
                    let origin = seen.get().expect("origin");
                    RawResponse::new(200, &[], good_record(origin, &bytes).to_string().as_bytes())
                } else {
                    RawResponse::new(status, &headers, b"")
                }
            });
            record.set(format!("http://{}", server.addr)).expect("set");

            let (code, v) = install_json(home.path(), &server, "install", "claude_code");

            assert_eq!(code, Some(1), "{status}: {v}");
            assert_eq!(v["reason"], "download-failed", "{status}");
            assert_eq!(v["exit_code"], expected, "{status}");
            assert_eq!(skills_dir_entries(home.path()), Vec::<String>::new());
        }
    }

    // ---- the update's own data safety -----------------------------------

    /// An update that cannot stage the package beside the install leaves the
    /// install in place and says so.
    #[cfg(unix)]
    #[test]
    fn update_says_the_destination_is_unchanged_when_it_cannot_stage_beside_it() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let dest = installed_bundle(home.path());
        let skills = dest.parent().expect("skills dir").to_path_buf();
        let server = serve(archive(&package()));
        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::write(skills.join("probe"), "").is_ok();

        let out = anc(home.path(), &server)
            .args(["skill", "update", "claude_code"])
            .output()
            .expect("anc spawn");

        std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        if writable {
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("the destination was left unchanged"),
            "stderr: {stderr}"
        );
        assert_eq!(
            read(&dest.join("SKILL.md")).as_deref(),
            Some("# installed\n")
        );
    }

    /// A staging write that fails is `write-failed`: the envelope names the
    /// path it could not write and the exit code, and the destination keeps
    /// what it held. The destination is a link to an empty directory whose
    /// parent is read-only, so the download beside the link succeeds and the
    /// staging directory beside the link's target cannot be created.
    #[cfg(unix)]
    #[test]
    fn a_staging_write_that_fails_is_write_failed_and_names_its_path() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("tempdir");
        let target = outside.path().join("agent-native-cli");
        std::fs::create_dir(&target).expect("mkdir target");
        let skills = home.path().join(".claude/skills");
        std::fs::create_dir_all(&skills).expect("mkdir skills");
        std::os::unix::fs::symlink(&target, skills.join("agent-native-cli")).expect("symlink");
        let server = serve(archive(&package()));
        let chmod = |mode| {
            std::fs::set_permissions(outside.path(), std::fs::Permissions::from_mode(mode))
                .expect("chmod")
        };
        chmod(0o555);
        if std::fs::create_dir(outside.path().join("probe")).is_ok() {
            chmod(0o755);
            eprintln!("skipped: a read-only directory is writable for this user");
            return;
        }

        let out = anc(home.path(), &server)
            .args(["skill", "install", "claude_code", "--output", "json"])
            .output()
            .expect("anc spawn");

        chmod(0o755);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let v: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("envelope is not JSON: {e}; stderr={stderr}"));
        assert_eq!(out.status.code(), Some(1), "{v} stderr={stderr}");
        assert_eq!(v["status"], "error");
        assert_eq!(v["reason"], "write-failed");
        assert_eq!(v["exit_code"], 1);
        let outside = std::fs::canonicalize(outside.path()).expect("canonicalize");
        let path = v["path"].as_str().expect("the envelope names the path");
        assert!(Path::new(path).starts_with(&outside), "{path}");
        assert!(
            v["message"].as_str().expect("message").contains(path),
            "{v}"
        );
        assert_eq!(v["next_step"]["action"], "fix-environment");
        assert_eq!(v["next_step"]["command"], "anc skill install claude_code");
        assert_eq!(
            std::fs::read_dir(&target).expect("read target").count(),
            0,
            "the destination was left empty"
        );
        assert_eq!(skills_dir_entries(home.path()), ["agent-native-cli"]);
    }
}
