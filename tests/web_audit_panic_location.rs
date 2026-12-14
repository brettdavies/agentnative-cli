//! Where a panic's report says it happened. A binary of its own, because the hook
//! and the locations it keeps belong to the process.

#![cfg(feature = "web")]

mod common;

use std::panic::catch_unwind;
use std::path::Path;
use std::sync::Arc;

use agentnative::panics::{describe, keep_locations};
use common::panicking::{Panics, panic_through_the_memo};

const RAISED_HERE_LINE: u32 = line!() + 2;
fn raise_here() {
    panic!("the same message");
}

fn raise_elsewhere() {
    panic!("the same message");
}

#[test]
fn a_panic_reports_where_it_was_raised_whatever_panicked_since() {
    keep_locations(false);
    let here = catch_unwind(raise_here).unwrap_err();
    std::thread::spawn(|| catch_unwind(raise_elsewhere).unwrap_err())
        .join()
        .unwrap();
    let same_message = describe(&*here);
    let (first, _) = panic_through_the_memo(Arc::new(Panics));
    std::thread::spawn(|| catch_unwind(|| panic!("transport bug")).unwrap_err())
        .join()
        .unwrap();
    let second = catch_unwind(|| panic!("a later bug")).unwrap_err();
    let (first, second) = (describe(&*first), describe(&*second));
    drop(std::panic::take_hook());
    let panicking_rs = Path::new("tests").join("common").join("panicking.rs");
    assert!(
        same_message.ends_with(&format!("({}:{RAISED_HERE_LINE})", file!())),
        "{same_message}"
    );
    assert!(
        first.starts_with(&format!("transport bug ({}:", panicking_rs.display())),
        "{first}"
    );
    assert!(
        second.starts_with(&format!("a later bug ({}:", file!())),
        "{second}"
    );
}

/// Set in the copy of this binary that the test below runs, which prints a panic.
const PRINTING_COPY: &str = "ANC_TEST_PRINTED_PANIC";

/// A panic in the standard library carries an absolute path, as a dependency's
/// does and this crate's in a `cargo install`. The hook prints on stderr for the
/// whole process, so a copy of this binary prints the panic and this one reads it.
#[test]
fn a_printed_panic_names_no_absolute_path() {
    if std::env::var_os(PRINTING_COPY).is_some() {
        keep_locations(true);
        catch_unwind(|| std::time::Duration::from_secs_f64(-1.0)).unwrap_err();
        return;
    }
    let copy = std::process::Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "--exact",
            "a_printed_panic_names_no_absolute_path",
            "--nocapture",
        ])
        .env(PRINTING_COPY, "1")
        .env_remove("RUST_BACKTRACE")
        .env_remove("RUST_LIB_BACKTRACE")
        .output()
        .expect("run this test binary again");
    let stderr = String::from_utf8_lossy(&copy.stderr);
    assert!(copy.status.success(), "{stderr}");
    assert!(stderr.contains("panicked at core/src/time.rs:"), "{stderr}");
    assert!(!stderr.contains("/rustc/"), "{stderr}");
}
