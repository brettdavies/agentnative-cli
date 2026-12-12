//! The release profile and the crate's panic handling have to agree: the test
//! profile always unwinds, so every other test passes whichever way a shipped
//! build handles a panic.

use std::fs;

#[test]
fn a_release_build_unwinds() {
    let manifest: toml::Table =
        toml::from_str(&fs::read_to_string("Cargo.toml").expect("read the manifest"))
            .expect("parse the manifest");
    let strategy = manifest["profile"]["release"]
        .get("panic")
        .and_then(toml::Value::as_str)
        .unwrap_or("unwind");
    assert_eq!(
        strategy, "unwind",
        "catch_unwind catches nothing under abort"
    );
}
