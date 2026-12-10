//! Writes a verified package beside its destination and swaps it in with a
//! rename, so the destination holds either what it held or the whole new
//! package, never a part of one.
//!
//! The package is written to a hidden sibling of the destination, so the
//! swap is a rename within one directory.

use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use super::archive::PackageFile;

/// A write beside the destination that failed: the path it was creating or
/// moving, the path that has to change before a rerun can succeed, and a
/// sentence saying what failed and where the install is.
#[derive(Debug, Clone)]
pub struct WriteError {
    pub path: PathBuf,
    pub fix: PathBuf,
    pub message: String,
}

impl WriteError {
    fn new(path: &Path, fix: &Path, message: String) -> Self {
        WriteError {
            path: path.to_path_buf(),
            fix: fix.to_path_buf(),
            message,
        }
    }
}

/// The sentence for a write to `path`, beside the destination in `dir`,
/// that failed with `cause`. It names `dir` because what was being written
/// is removed before anyone reads it, and `dir` is the directory that has
/// to be writable and have space.
pub fn could_not_write(path: &Path, dir: &Path, cause: impl fmt::Display) -> String {
    format!(
        "could not write {} in {}, so the destination was left unchanged: {cause}; once {} is writable and has space, run the command again",
        path.display(),
        dir.display(),
        dir.display()
    )
}

/// Maps an I/O error from a write to `path`, beside the destination in
/// `dir`, into a [`WriteError`] whose path to change is `dir`.
fn at<'a>(path: &'a Path, dir: &'a Path) -> impl FnOnce(io::Error) -> WriteError + 'a {
    move |e| WriteError::new(path, dir, could_not_write(path, dir, e))
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// A hidden sibling of `dest` for one step of an install, named for this
/// process so two runs side by side do not share it.
pub fn sibling(dest: &Path, step: &str) -> PathBuf {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    dest.with_file_name(format!(".{name}.anc-{step}-{}", std::process::id()))
}

/// Removes the path it holds when dropped, whatever it is, so a step that
/// fails or returns early leaves nothing beside the destination. A path that
/// was renamed away or never created is not an error.
pub struct Cleanup(pub PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = match fs::symlink_metadata(&self.0) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&self.0),
            Ok(_) => fs::remove_file(&self.0),
            Err(_) => Ok(()),
        };
    }
}

/// Creates an empty file at `path` for a download to write, failing when
/// anything is already there.
pub fn create_exclusive(path: &Path) -> Result<(), WriteError> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
        .map_err(at(path, path.parent().unwrap_or(path)))
}

/// Creates the directory `dest` goes in, where every write beside it lands.
/// An error names the nearest path that exists, the directory itself when a
/// dangling link stands there, because that is what has to change.
pub fn create_parent(dest: &Path) -> Result<(), WriteError> {
    let Some(parent) = dest.parent() else {
        return Ok(());
    };
    fs::create_dir_all(parent).map_err(|e| cannot_create(parent, e))
}

/// The error for a `parent` that could not be created, naming the nearest
/// path that exists, looked up after the failure so a component created
/// before it counts. When that path is a link to nothing, the message says
/// so, because `File exists` alone sends a reader to `mkdir`.
fn cannot_create(parent: &Path, e: io::Error) -> WriteError {
    let within = nearest(parent);
    let cause = match fs::read_link(within) {
        Ok(target) if !within.exists() => format!(
            "{} is a link to {}, which does not exist",
            within.display(),
            target.display()
        ),
        _ => e.to_string(),
    };
    let place = if within == parent {
        String::new()
    } else {
        format!(" in {}", within.display())
    };
    WriteError::new(
        parent,
        within,
        format!(
            "could not create {}{place}, so the destination was left unchanged: {cause}; once {} is a writable directory, run the command again",
            parent.display(),
            within.display()
        ),
    )
}

/// The nearest path at or above `path` that exists, a dangling link
/// included.
fn nearest(path: &Path) -> &Path {
    path.ancestors()
        .find(|a| fs::symlink_metadata(a).is_ok())
        .unwrap_or(path)
}

/// The writes an install makes beside `dest`, and beside `target` where a
/// link sends the swap, judged without writing. The directory `dest` goes
/// in has to be one this process may write in, or one `create_parent` can
/// create; the directory `target` is in has to be writable. The error is
/// the one the live run's first failing write gives, with `path` the
/// directory the write would be in and `fix` the directory to change. Free
/// space and quota are not judged, and off unix only that each directory is
/// one.
pub fn check_writes(dest: &Path, target: &Path) -> Result<(), WriteError> {
    let Some(parent) = dest.parent() else {
        return Ok(());
    };
    if !parent.is_dir() {
        return may_create_in(nearest(parent)).map_err(|e| cannot_create(parent, e));
    }
    for (beside, step) in [(dest, "download"), (target, "install")] {
        let dir = beside.parent().unwrap_or(beside);
        may_create_in(dir).map_err(|e| WriteError {
            path: dir.to_path_buf(),
            ..at(&sibling(beside, step), dir)(e)
        })?;
    }
    Ok(())
}

/// Whether this process may create entries in `dir`, by the kernel's own
/// check: mode bits, ACLs, a read-only mount. A path that is not a
/// directory fails as `create_dir_all` fails on it.
#[cfg(unix)]
fn may_create_in(dir: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    if !dir.is_dir() {
        return Err(io::Error::from_raw_os_error(libc::EEXIST));
    }
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes())?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call, and
    // `faccessat` only reads it.
    let status = unsafe {
        libc::faccessat(
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(unix))]
fn may_create_in(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        Ok(())
    } else {
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

/// Writes `files` into a new directory at `staging`. Every path was checked
/// by the archive reader, so each stays inside `staging`. A file that exists
/// already is an error.
pub fn write_package(files: &[PackageFile], staging: &Path) -> Result<(), WriteError> {
    let dir = staging.parent().unwrap_or(staging);
    clear(staging).map_err(at(staging, dir))?;
    fs::create_dir(staging).map_err(at(staging, dir))?;
    for file in files {
        let target = staging.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(at(parent, dir))?;
        }
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(at(&target, dir))?;
        out.write_all(&file.data).map_err(at(&target, dir))?;
        set_mode(&out, file.executable).map_err(at(&target, dir))?;
    }
    Ok(())
}

fn clear(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
fn set_mode(file: &fs::File, executable: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if executable { 0o755 } else { 0o644 };
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_file: &fs::File, _executable: bool) -> io::Result<()> {
    Ok(())
}

/// Puts `staging` at `dest`, where nothing is installed: `dest` is absent,
/// or an empty directory, which is removed first.
pub fn move_in(staging: &Path, dest: &Path, empty_dir: bool) -> Result<(), WriteError> {
    if empty_dir {
        fs::remove_dir(dest).map_err(|e| {
            WriteError::new(
                dest,
                dest,
                format!(
                    "could not replace the empty directory at {}, so it was left unchanged: {e}",
                    dest.display()
                ),
            )
        })?;
    }
    fs::rename(staging, dest).map_err(|e| {
        WriteError::new(
            dest,
            dest,
            format!(
                "could not move the new install into {}: {e}",
                dest.display()
            ),
        )
    })
}

/// Puts `staging` in place of the install at `dest`. The install moves to
/// `aside` first, and is deleted only once `staging` is in place. When the
/// swap fails the install is moved back, and the error says where it is if
/// even that fails. `rename` is a parameter so a test can fail one of the moves.
///
/// The error's path is `dest` when the install is there, and `aside` when it
/// could not be moved back.
pub fn swap_in(
    staging: &Path,
    dest: &Path,
    aside: &Path,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), WriteError> {
    rename(dest, aside).map_err(|e| {
        WriteError::new(
            dest,
            dest,
            format!(
                "could not move the install at {} aside to {}, so it was left unchanged: {e}",
                dest.display(),
                aside.display()
            ),
        )
    })?;
    if let Err(e) = rename(staging, dest) {
        return match rename(aside, dest) {
            Ok(()) => Err(WriteError::new(
                dest,
                dest,
                format!(
                    "could not move the new install into {}, so the install was restored: {e}",
                    dest.display()
                ),
            )),
            Err(_) => Err(WriteError::new(
                aside,
                aside,
                format!(
                    "the update failed ({e}) and could not move the install back to {}. The install is at {}; move it back to {} once nothing is there.",
                    dest.display(),
                    aside.display(),
                    dest.display()
                ),
            )),
        };
    }
    if let Err(e) = fs::remove_dir_all(aside) {
        eprintln!(
            "warning: the update succeeded, but the replaced install at {} could not be removed: {e}",
            aside.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(path: &str, data: &[u8], executable: bool) -> PackageFile {
        PackageFile {
            path: path.into(),
            executable,
            data: data.to_vec(),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_package_is_written_with_nested_directories_and_modes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let staging = tmp.path().join("stage");
        let files = [
            pkg("SKILL.md", b"skill", false),
            pkg("bin/check-update", b"#!/bin/sh\n", true),
            pkg("a/b/c.md", b"c", false),
        ];

        write_package(&files, &staging).expect("write");

        assert_eq!(fs::read(staging.join("a/b/c.md")).expect("read"), b"c");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode =
                |p: &str| fs::metadata(staging.join(p)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode("bin/check-update"), 0o755);
            assert_eq!(mode("SKILL.md"), 0o644);
        }
    }

    #[test]
    fn a_stale_staging_directory_is_replaced_not_merged() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let staging = tmp.path().join("stage");
        fs::create_dir(&staging).expect("mkdir");
        fs::write(staging.join("stale"), "x").expect("write");

        write_package(&[pkg("SKILL.md", b"s", false)], &staging).expect("write");

        assert_eq!(names(&staging), ["SKILL.md"]);
    }

    #[test]
    fn a_download_file_is_created_only_where_nothing_exists() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("download");

        create_exclusive(&path).expect("first create");

        assert!(create_exclusive(&path).is_err());
    }

    #[test]
    fn cleanup_removes_a_file_a_directory_and_a_missing_path() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("f");
        let dir = tmp.path().join("d");
        fs::write(&file, "x").expect("write");
        fs::create_dir_all(dir.join("n")).expect("mkdir");

        drop(Cleanup(file));
        drop(Cleanup(dir));
        drop(Cleanup(tmp.path().join("missing")));

        assert_eq!(names(tmp.path()), Vec::<String>::new());
    }

    fn install_and_staging(tmp: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let dest = tmp.join("install");
        let staging = tmp.join("staging");
        fs::create_dir(&dest).expect("mkdir");
        fs::write(dest.join("old"), "old").expect("write");
        fs::create_dir(&staging).expect("mkdir");
        fs::write(staging.join("new"), "new").expect("write");
        (dest, staging, tmp.join("aside"))
    }

    #[test]
    fn a_swap_puts_the_staging_directory_in_place_and_drops_the_old_install() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dest, staging, aside) = install_and_staging(tmp.path());

        swap_in(&staging, &dest, &aside, |a, b| fs::rename(a, b)).expect("swap");

        assert_eq!(names(&dest), ["new"]);
        assert_eq!(names(tmp.path()), ["install"]);
    }

    #[test]
    fn a_swap_that_cannot_place_the_staging_directory_restores_the_install() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dest, staging, aside) = install_and_staging(tmp.path());
        let missing = staging.clone();
        let rename = move |from: &Path, to: &Path| {
            if from == missing {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                fs::rename(from, to)
            }
        };

        let err = swap_in(&staging, &dest, &aside, rename).expect_err("swap fails");

        assert!(
            err.to_string().contains("the install was restored"),
            "{err}"
        );
        assert_eq!(names(&dest), ["old"]);
        assert_eq!(names(tmp.path()), ["install", "staging"]);
    }

    #[test]
    fn a_swap_that_cannot_restore_says_where_the_install_is() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dest, staging, aside) = install_and_staging(tmp.path());
        let (stage_from, aside_from) = (staging.clone(), aside.clone());
        let rename = move |from: &Path, to: &Path| {
            if from == stage_from || from == aside_from {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                fs::rename(from, to)
            }
        };

        let err = swap_in(&staging, &dest, &aside, rename).expect_err("swap fails");

        let message = err.to_string();
        assert!(
            message.contains(&format!(
                "The install is at {}; move it back to {} once nothing is there.",
                aside.display(),
                dest.display()
            )),
            "{message}"
        );
        assert_eq!(names(&aside), ["old"]);
    }

    #[test]
    fn a_swap_that_cannot_move_the_install_aside_leaves_it_alone() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dest, staging, aside) = install_and_staging(tmp.path());
        let rename = |_: &Path, _: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));

        let err = swap_in(&staging, &dest, &aside, rename).expect_err("swap fails");

        assert!(
            err.to_string().contains("so it was left unchanged"),
            "{err}"
        );
        assert_eq!(names(&dest), ["old"]);
    }

    /// A failed swap names the install's path while the install is there,
    /// and the path it was moved aside to when it could not be moved back.
    #[test]
    fn a_failed_swap_names_where_the_install_is() {
        for (case, at_aside) in [("aside", false), ("move in", false), ("restore", true)] {
            let tmp = tempfile::tempdir().expect("tempdir");
            let (dest, staging, aside) = install_and_staging(tmp.path());
            let blocked = match case {
                "aside" => vec![dest.clone()],
                "move in" => vec![staging.clone()],
                _ => vec![staging.clone(), aside.clone()],
            };
            let rename = move |from: &Path, to: &Path| {
                if blocked.iter().any(|b| b == from) {
                    Err(io::Error::from(io::ErrorKind::PermissionDenied))
                } else {
                    fs::rename(from, to)
                }
            };

            let err = swap_in(&staging, &dest, &aside, rename).expect_err(case);

            let install = if at_aside { &aside } else { &dest };
            assert_eq!(&err.path, install, "{case}");
            assert_eq!(names(&err.path), ["old"], "{case}");
        }
    }

    /// A move into an empty destination that cannot remove it leaves it as
    /// it was, and one whose rename fails names the destination.
    #[test]
    fn a_failed_move_in_names_the_destination() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (dest, staging, _) = install_and_staging(tmp.path());

        let err = move_in(&staging, &dest, true).expect_err("dest is not empty");

        assert_eq!(err.path, dest);
        assert!(err.message.contains("left unchanged"), "{err}");
        assert_eq!(names(&dest), ["old"]);

        let absent = tmp.path().join("absent");
        let err = move_in(&tmp.path().join("missing"), &absent, false).expect_err("no staging");

        assert_eq!(err.path, absent);
    }

    /// The directory a missing parent cannot be created in is the one to
    /// make writable, so the message names it; the parent itself does not
    /// exist.
    #[cfg(unix)]
    #[test]
    fn a_parent_that_cannot_be_created_names_the_directory_it_goes_in() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().expect("tempdir");
        let host = tmp.path().join(".claude");
        fs::create_dir(&host).expect("host");
        fs::set_permissions(&host, fs::Permissions::from_mode(0o555)).expect("chmod");
        let parent = host.join("skills");

        let err = create_parent(&parent.join("agent-native-cli")).expect_err("read-only");
        fs::set_permissions(&host, fs::Permissions::from_mode(0o755)).expect("chmod");

        assert_eq!(err.path, parent);
        let expected = format!(
            "could not create {} in {}",
            parent.display(),
            host.display()
        );
        assert!(err.message.starts_with(&expected), "{err}");
        assert!(err.message.ends_with("run the command again"), "{err}");
    }

    /// A dangling link where the parent goes is what has to change, so the
    /// message names the link, not the directory it sits in.
    #[cfg(unix)]
    #[test]
    fn a_dangling_link_at_the_parent_is_the_directory_named() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let host = tmp.path().join(".claude");
        fs::create_dir(&host).expect("host");
        let parent = host.join("skills");
        let nowhere = tmp.path().join("nowhere");
        std::os::unix::fs::symlink(&nowhere, &parent).expect("symlink");

        let err = create_parent(&parent.join("agent-native-cli")).expect_err("dangling link");

        assert_eq!(err.path, parent);
        let expected = format!("once {} is a writable directory", parent.display());
        assert!(err.message.contains(&expected), "{err}");
        let link = format!(
            "{} is a link to {}, which does not exist",
            parent.display(),
            nowhere.display()
        );
        assert!(err.message.contains(&link), "{err}");
    }

    /// A write that fails beside the destination says what to do, as every
    /// other `fix-environment` message does.
    #[cfg(unix)]
    #[test]
    fn a_download_file_that_cannot_be_created_says_what_to_do() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("skills");
        fs::create_dir(&dir).expect("dir");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).expect("chmod");

        let err = create_exclusive(&dir.join("download")).expect_err("read-only");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");

        assert!(
            err.message.contains(&format!("in {}", dir.display())),
            "{err}"
        );
        assert!(err.message.ends_with("run the command again"), "{err}");
    }

    #[test]
    fn a_sibling_is_hidden_and_beside_the_destination() {
        let dest = Path::new("/h/.claude/skills/agent-native-cli");
        let staged = sibling(dest, "install");
        assert_eq!(staged.parent(), dest.parent());
        let name = staged.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(".agent-native-cli.anc-install-"), "{name}");
    }
}
