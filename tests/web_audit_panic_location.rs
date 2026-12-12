//! Where a panic's report says it happened. A binary of its own, because the hook
//! and the locations it keeps belong to the process.

#![cfg(feature = "web")]

mod common;

use std::panic::catch_unwind;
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
    let second = catch_unwind(|| panic!("a later bug")).unwrap_err();
    let (first, second) = (describe(&*first), describe(&*second));
    drop(std::panic::take_hook());
    assert!(
        same_message.ends_with(&format!(
            "(tests/web_audit_panic_location.rs:{RAISED_HERE_LINE})"
        )),
        "{same_message}"
    );
    assert!(
        first.starts_with("transport bug (tests/common/panicking.rs:"),
        "{first}"
    );
    assert!(
        second.starts_with("a later bug (tests/web_audit_panic_location.rs:"),
        "{second}"
    );
}
