//! Pins `scripts/sync-spec.sh`: it reads `src/data/spec/` from
//! `brettdavies/agentnative-site`, picks the latest release tag by default,
//! falls back to a local site checkout only on a transport or auth failure,
//! and leaves the vendored tree as it was when a run fails. A stub `gh` on
//! `PATH` answers the GitHub API from throwaway git repositories, and fails
//! the way `gh` does: the error body on stdout and `gh: <message> (HTTP <n>)`
//! on stderr. Each test runs a copy of the script, so it writes into a
//! temporary `src/principles/spec/`.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SITE: &str = "brettdavies/agentnative-site";
/// Split so a grep for links to the spec repository, which this stub fixture
/// is not, finds nothing here.
const SPEC_REPO: &str = concat!("brettdavies/", "agentnative");
const OLD_TAG: &str = "v0.0.1797000000-gaaaaaaa";
const NEW_TAG: &str = "v0.0.1797273852-gbbbbbbb";

/// Git variables that would point a git call at another repository.
const GIT_ENV: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_PREFIX",
    "GIT_COMMON_DIR",
];

const STUB_GH: &str = r#"#!/usr/bin/env bash
set -u
offline() {
  echo "error connecting to api.github.com" >&2
  echo "check your internet connection or https://githubstatus.com" >&2
  exit 1
}
http_error() {
  printf '{"message":"%s","status":"%s"}' "$2" "$1"
  echo "gh: $2 (HTTP $1)" >&2
  exit 1
}
[[ -z "${STUB_GH_OFFLINE:-}" ]] || offline
endpoint=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -H | --jq) shift ;;
    repos/*) endpoint="$1" ;;
  esac
  shift
done
IFS=/ read -r _ owner repo rest <<<"$endpoint"
git_dir="$STUB_GH_REPOS/$owner/$repo"
[[ -d "$git_dir" ]] || http_error 404 "Not Found"
g() { git -C "$git_dir" "$@"; }
case "$rest" in
  git/matching-refs/tags/v) g tag --list 'v*' ;;
  commits/*)
    ref="${rest#commits/}"
    g rev-parse --verify --quiet "$ref^{commit}" || http_error 422 "No commit found for SHA: $ref"
    ;;
  contents/*)
    path="${rest#contents/}"
    ref="${path##*\?ref=}"
    path="${path%\?ref=*}"
    type="$(g cat-file -t "$ref:$path" 2>/dev/null)" || http_error 404 "Not Found"
    if [[ "$type" == tree ]]; then
      g ls-tree --name-only "$ref:$path"
      exit
    fi
    if [[ -n "${STUB_GH_FILES_BEFORE_OFFLINE:-}" ]]; then
      count=$(($(<"$STUB_GH_COUNTER") + 1))
      echo "$count" >"$STUB_GH_COUNTER"
      ((count <= STUB_GH_FILES_BEFORE_OFFLINE)) || offline
    fi
    g show "$ref:$path"
    ;;
  *) http_error 404 "Not Found" ;;
esac
"#;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .args([
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null");
    for var in GIT_ENV {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("git runs");
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// The files the script vendors, as the site holds them at `version`.
fn spec_files(version: &str) -> Vec<(&'static str, String)> {
    vec![
        ("VERSION", format!("{version}\n")),
        ("CHANGELOG.md", format!("# Changelog\n\n## {version}\n")),
        ("principles/p1-one.md", format!("# P1 at {version}\n")),
        ("principles/p2-two.md", format!("# P2 at {version}\n")),
        ("principles/scoring.md", format!("# Scoring at {version}\n")),
        (
            "principles/flag-names.md",
            format!("# Flags at {version}\n"),
        ),
    ]
}

/// What `src/principles/spec/` holds once it is vendored at `version`: the
/// spec files and the two files the CLI writes itself.
fn vendored(version: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files: BTreeMap<String, Vec<u8>> = spec_files(version)
        .into_iter()
        .map(|(path, body)| (path.to_string(), body.into_bytes()))
        .collect();
    files.insert("README.md".into(), b"# CLI note\n".to_vec());
    files.insert(".markdownlint-cli2.yaml".into(), b"config: {}\n".to_vec());
    files
}

fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(current) = dirs.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let key = path.strip_prefix(dir).unwrap().display().to_string();
                files.insert(key, fs::read(&path).unwrap());
            }
        }
    }
    files
}

fn write_all(root: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (path, body) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
}

/// A site repository and a spec-shaped repository behind a stub `gh`, and a
/// copy of the script whose `src/principles/spec/` starts vendored at
/// `seeded`.
struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    fn new(seeded: &str) -> Self {
        let fixture = Fixture {
            tmp: tempfile::tempdir().expect("tempdir"),
        };
        fixture.build_site();
        fixture.build_spec_repo();

        let scripts = fixture.cli().join("scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::copy(
            repo_root().join("scripts/sync-spec.sh"),
            scripts.join("sync-spec.sh"),
        )
        .unwrap();
        write_all(&fixture.dest(), &vendored(seeded));

        let bin = fixture.tmp.path().join("bin");
        fs::create_dir(&bin).unwrap();
        fs::write(bin.join("gh"), STUB_GH).unwrap();
        fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(fixture.counter(), "0\n").unwrap();
        fixture
    }

    fn repo(&self, slug: &str) -> PathBuf {
        self.tmp.path().join("repos").join(slug)
    }

    fn site(&self) -> PathBuf {
        self.repo(SITE)
    }

    fn cli(&self) -> PathBuf {
        self.tmp.path().join("cli")
    }

    fn dest(&self) -> PathBuf {
        self.cli().join("src/principles/spec")
    }

    fn counter(&self) -> PathBuf {
        self.tmp.path().join("gh-files")
    }

    /// Release tags at 0.7.0 and 0.8.0, a `v9.9.9` tag that is not a release
    /// stamp, and `dev` checked out one commit past the newer tag.
    fn build_site(&self) {
        let site = self.site();
        fs::create_dir_all(&site).unwrap();
        git(&site, &["init", "--quiet", "--initial-branch=main"]);
        let commit = |version: &str| {
            for (path, body) in spec_files(version) {
                let path = site.join("src/data/spec").join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, body).unwrap();
            }
            fs::write(site.join("src/data/spec/README.md"), "# Site note\n").unwrap();
            git(&site, &["add", "-A"]);
            git(&site, &["commit", "--quiet", "-m", version]);
        };
        commit("0.7.0");
        git(&site, &["tag", OLD_TAG]);
        git(&site, &["tag", "v9.9.9"]);
        commit("0.8.0");
        git(&site, &["tag", "-a", "-m", "release", NEW_TAG]);
        git(&site, &["switch", "--quiet", "-c", "dev"]);
        commit("0.9.0-dev");
    }

    /// The spec repository's layout: `VERSION` and `principles/` at the root,
    /// and a `v0.8.0` tag.
    fn build_spec_repo(&self) {
        let spec = self.repo(SPEC_REPO);
        fs::create_dir_all(spec.join("principles")).unwrap();
        fs::write(spec.join("VERSION"), "0.8.0\n").unwrap();
        fs::write(spec.join("principles/p1-one.md"), "# P1\n").unwrap();
        git(&spec, &["init", "--quiet", "--initial-branch=main"]);
        git(&spec, &["add", "-A"]);
        git(&spec, &["commit", "--quiet", "-m", "spec"]);
        git(&spec, &["tag", "v0.8.0"]);
    }

    fn short_sha(&self, rev: &str) -> String {
        git(&self.site(), &["rev-parse", &format!("{rev}^{{commit}}")])[..7].to_string()
    }

    /// The copied script, with no local fallback unless a test sets
    /// `SPEC_ROOT`.
    fn sync(&self) -> Command {
        let path = format!(
            "{}:{}",
            self.tmp.path().join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new("bash");
        cmd.arg(self.cli().join("scripts/sync-spec.sh"))
            .env("PATH", path)
            .env("STUB_GH_REPOS", self.tmp.path().join("repos"))
            .env("STUB_GH_COUNTER", self.counter())
            .env("SPEC_ROOT", self.tmp.path().join("no-checkout"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env_remove("SPEC_REF")
            .env_remove("SPEC_REMOTE_URL");
        for var in GIT_ENV {
            cmd.env_remove(var);
        }
        cmd
    }
}

fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn no_arguments_vendors_the_latest_release_tag_and_changes_nothing_current() {
    let fixture = Fixture::new("0.8.0");
    let output = fixture.sync().output().unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stdout}{stderr}");
    let line = format!(
        "vendoring {NEW_TAG} ({}) from github.com:{SITE} via gh api",
        fixture.short_sha(NEW_TAG)
    );
    assert!(stdout.lines().any(|l| l == line), "{stdout}");
    assert_eq!(snapshot(&fixture.dest()), vendored("0.8.0"));
}

#[test]
fn ref_dev_reads_the_site_dev_branch_and_prints_its_short_sha() {
    let fixture = Fixture::new("0.8.0");
    let output = fixture.sync().args(["--ref", "dev"]).output().unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stdout}{stderr}");
    let line = format!(
        "vendoring dev ({}) from github.com:{SITE} via gh api",
        fixture.short_sha("dev")
    );
    assert!(stdout.lines().any(|l| l == line), "{stdout}");
    assert_eq!(snapshot(&fixture.dest()), vendored("0.9.0-dev"));
}

#[test]
fn a_gh_failure_falls_back_to_the_local_site_checkout_through_git_show() {
    let fixture = Fixture::new("0.7.0");
    let output = fixture
        .sync()
        .env("STUB_GH_OFFLINE", "1")
        .env("SPEC_ROOT", fixture.site())
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(
        stderr.contains("error connecting to api.github.com"),
        "{stderr}"
    );
    assert!(stderr.contains("falling back to local"), "{stderr}");
    let line = format!(
        "vendoring {NEW_TAG} ({}) from local {}",
        fixture.short_sha(NEW_TAG),
        fixture.site().display()
    );
    assert!(stdout.lines().any(|l| l == line), "{stdout}");
    // The checkout's working tree is `dev` at 0.9.0-dev, so 0.8.0 came from
    // the tag.
    assert_eq!(snapshot(&fixture.dest()), vendored("0.8.0"));
}

#[test]
fn a_ref_the_site_does_not_have_exits_1_without_falling_back() {
    let fixture = Fixture::new("0.8.0");
    // A checkout that has v0.8.0, so a fallback would succeed.
    let clone = fixture.tmp.path().join("clone");
    git(
        fixture.tmp.path(),
        &[
            "clone",
            "--quiet",
            &fixture.site().display().to_string(),
            "clone",
        ],
    );
    git(&clone, &["tag", "v0.8.0", "origin/main"]);
    let output = fixture
        .sync()
        .args(["--ref", "v0.8.0"])
        .env("SPEC_ROOT", &clone)
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    let error = format!("error: ref v0.8.0 not found on {SITE} (latest release tag {NEW_TAG})");
    assert!(stderr.lines().any(|l| l == error), "{stderr}");
    assert!(
        stderr.lines().any(|l| l == "fix: scripts/sync-spec.sh"),
        "{stderr}"
    );
    assert!(!stderr.contains("falling back"), "{stderr}");
    assert!(!stdout.contains("vendoring"), "{stdout}");
    assert_eq!(snapshot(&fixture.dest()), vendored("0.8.0"));
}

#[test]
fn a_remote_naming_the_spec_repo_exits_1_before_writing_any_file() {
    let fixture = Fixture::new("0.8.0");
    let url = format!("https://github.com/{SPEC_REPO}.git");
    for args in [&[][..], &["--ref", "v0.8.0"][..]] {
        let output = fixture
            .sync()
            .args(args)
            .env("SPEC_REMOTE_URL", &url)
            .output()
            .unwrap();
        let (stdout, stderr) = text(&output);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {stdout}{stderr}");
        assert!(stderr.contains(&format!("{SPEC_REPO} ")), "{stderr}");
        assert!(stderr.contains("release tag"), "{stderr}");
        assert!(
            stderr
                .lines()
                .any(|l| l.starts_with("fix: env -u SPEC_REMOTE_URL scripts/sync-spec.sh")),
            "{stderr}"
        );
        if !args.is_empty() {
            assert!(
                stderr.contains(&format!(
                    "ref v0.8.0 of {SPEC_REPO} carries no src/data/spec/VERSION"
                )),
                "{stderr}"
            );
        }
        assert_eq!(snapshot(&fixture.dest()), vendored("0.8.0"), "{args:?}");
    }
}

#[test]
fn a_gh_failure_after_the_first_file_exits_1_and_leaves_the_tree_unchanged() {
    let fixture = Fixture::new("0.7.0");
    let output = fixture
        .sync()
        .env("STUB_GH_FILES_BEFORE_OFFLINE", "1")
        // A checkout a fallback could read, so a fallback would change the tree.
        .env("SPEC_ROOT", fixture.site())
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("src/principles/spec/ is unchanged"),
        "{stderr}"
    );
    assert!(!stderr.contains("falling back"), "{stderr}");
    assert_eq!(snapshot(&fixture.dest()), vendored("0.7.0"));
}

#[test]
fn help_prints_the_whole_header_and_no_code_line() {
    let script = fs::read_to_string(repo_root().join("scripts/sync-spec.sh")).unwrap();
    let lines: Vec<&str> = script.lines().collect();
    let end = 1 + lines[1..]
        .iter()
        .position(|l| !l.starts_with('#'))
        .expect("a line of code follows the header");
    let header: String = lines[1..end]
        .iter()
        .map(|l| format!("{}\n", l.strip_prefix("# ").unwrap_or(&l[1..])))
        .collect();
    let output = Command::new("bash")
        .arg(repo_root().join("scripts/sync-spec.sh"))
        .arg("--help")
        .output()
        .unwrap();
    let (stdout, stderr) = text(&output);
    assert!(output.status.success(), "{stderr}");
    assert!(
        !stdout.contains("set -euo pipefail"),
        "--help printed code: {stdout}"
    );
    assert_eq!(stdout, header);
    assert_eq!(
        lines[end], "set -euo pipefail",
        "the header runs up to the first line of code"
    );
}
