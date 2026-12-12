//! Pins the git-hardening surface of `scripts/sync-web-audit.sh`: every git
//! call runs with user and system config disabled, credential prompts off,
//! the ambient git environment variables stripped, and the five `-c` flags
//! applied. A `git` shim on `PATH` records what the first invocation received
//! and then fails, so the test needs no network and no site checkout.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

const EXPECTED_FLAGS: [&str; 10] = [
    "-c",
    "credential.helper=",
    "-c",
    "core.askPass=",
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.https.allow=always",
    "-c",
    "http.followRedirects=false",
];

/// Every environment variable the script must strip before calling git:
/// the SSH, proxy, askpass, exec-path, and template overrides, config from
/// the environment, and the paths that redirect a repository's work tree,
/// index, object store, common directory, or git directory.
const STRIPPED: [&str; 13] = [
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_PROXY_COMMAND",
    "GIT_ASKPASS",
    "GIT_EXEC_PATH",
    "GIT_TEMPLATE_DIR",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
];

fn repo_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn every_git_call_carries_the_hardening_flags_and_environment() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let shim_dir = tmp.path().join("bin");
    fs::create_dir(&shim_dir).unwrap();
    let log = tmp.path().join("git.log");
    let shim = shim_dir.join("git");
    fs::write(
        &shim,
        format!(
            "#!/usr/bin/env bash\n\
             {{\n\
               printf 'ARGV'; for a in \"$@\"; do printf ' [%s]' \"$a\"; done; printf '\\n'\n\
               printf 'GIT_CONFIG_GLOBAL=%s\\n' \"${{GIT_CONFIG_GLOBAL-<unset>}}\"\n\
               printf 'GIT_CONFIG_SYSTEM=%s\\n' \"${{GIT_CONFIG_SYSTEM-<unset>}}\"\n\
               printf 'GIT_TERMINAL_PROMPT=%s\\n' \"${{GIT_TERMINAL_PROMPT-<unset>}}\"\n\
               for v in {stripped}; do\n\
                 printf '%s=%s\\n' \"$v\" \"${{!v-<unset>}}\"\n\
               done\n\
             }} >> {log}\n\
             exit 1\n",
            log = log.display(),
            stripped = STRIPPED.join(" ")
        ),
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();

    let path = format!(
        "{}:{}",
        shim_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let dest = tmp.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let mut cmd = Command::new("bash");
    cmd.arg(repo_root().join("scripts/sync-web-audit.sh"))
        .arg("--check")
        .env("PATH", path)
        .env("WEB_AUDIT_SITE_SHA", "0".repeat(40))
        .env("WEB_AUDIT_DEST_ROOT", &dest)
        .env(
            "WEB_AUDIT_SITE_REMOTE_URL",
            "https://example.invalid/site.git",
        );
    for var in STRIPPED {
        cmd.env(var, "leaked");
    }
    let output = cmd.output().expect("run the sync script");
    assert!(
        !output.status.success(),
        "the shim fails every git call, so the script must fail"
    );

    let recorded = fs::read_to_string(&log).expect("the shim recorded the first git call");
    let argv_line = recorded
        .lines()
        .find(|l| l.starts_with("ARGV"))
        .expect("argv line");
    let expected: String = EXPECTED_FLAGS.iter().map(|f| format!(" [{f}]")).collect();
    assert!(
        argv_line.starts_with(&format!("ARGV{expected}")),
        "the five -c flags lead every git invocation: {argv_line}"
    );
    for line in [
        "GIT_CONFIG_GLOBAL=/dev/null",
        "GIT_CONFIG_SYSTEM=/dev/null",
        "GIT_TERMINAL_PROMPT=0",
    ] {
        assert!(recorded.contains(line), "{line} missing from {recorded}");
    }
    for var in STRIPPED {
        assert!(
            recorded.contains(&format!("{var}=<unset>")),
            "{var} must be stripped: {recorded}"
        );
    }
}

#[test]
fn an_unresolvable_pin_fails_naming_the_sha() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let sha = "f".repeat(40);
    let output = Command::new("bash")
        .arg(repo_root().join("scripts/sync-web-audit.sh"))
        .arg("--check")
        .env("WEB_AUDIT_SITE_SHA", &sha)
        .env("WEB_AUDIT_DEST_ROOT", tmp.path())
        .env("WEB_AUDIT_SITE_REPO", repo_root())
        .output()
        .expect("run the sync script");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&sha), "{stderr}");
    assert!(stderr.contains("is not in"), "{stderr}");
}

#[test]
fn a_short_pin_is_rejected_before_any_git_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let output = Command::new("bash")
        .arg(repo_root().join("scripts/sync-web-audit.sh"))
        .arg("--pin")
        .arg("abc123")
        .env("WEB_AUDIT_DEST_ROOT", tmp.path())
        .output()
        .expect("run the sync script");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("full 40-hex commit SHA"), "{stderr}");
}

#[test]
fn list_names_every_vendored_path_with_the_pin_last() {
    let output = Command::new("bash")
        .arg(repo_root().join("scripts/sync-web-audit.sh"))
        .arg("--list")
        .output()
        .expect("run the sync script");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let paths: Vec<&str> = stdout.lines().collect();
    assert_eq!(paths.last(), Some(&"src/web_audit/vendored/SITE_SHA"));
    for path in &paths {
        assert!(
            repo_root().join(path).exists(),
            "{path} is not in this repository"
        );
    }
    assert!(paths.contains(&"src/web_audit/vendored/registry.yaml"));
    assert!(paths.contains(&"tests/fixtures/web-audit-conformance"));
}

/// Reaches the site repository; set `WEB_AUDIT_SYNC_ONLINE=1` to run it.
#[test]
#[ignore = "fetches the pinned commit from GitHub"]
fn the_committed_copies_match_the_pin_over_the_network() {
    let output = Command::new("bash")
        .arg(repo_root().join("scripts/sync-web-audit.sh"))
        .arg("--check")
        .output()
        .expect("run the sync script");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("ok:"), "{stdout}");
}
