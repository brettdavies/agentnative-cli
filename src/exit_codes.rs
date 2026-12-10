//! The exit table `anc audit` and `anc web` share: the four codes both
//! return, and the text `--help` and the README print for them.

/// The exit table's text. A macro so `--help` can splice it into its
/// literal `after_help` strings with `concat!` and [`EXIT_TABLE`] stays the
/// same bytes. Every line holds for both verbs; an outcome only one of them
/// has belongs in that verb's own `after_help`.
#[doc(hidden)]
#[macro_export]
macro_rules! exit_table {
    () => {
        "Exit codes:
  0  clean: no check warned or failed
  1  warnings only: a check warned, and none failed
  2  failures present: a check failed, or a usage error
  3  could not check: a check errored, or none applied"
    };
}

/// No check warned or failed.
pub const EXIT_CLEAN: i32 = 0;
/// Warnings only: a check warned, and none failed.
pub const EXIT_WARNINGS: i32 = 1;
/// Failures present: a check failed, or a usage error. `anc audit` also
/// returns it for a target it cannot open.
pub const EXIT_FAILURES: i32 = 2;
/// Could not check: a check errored, or none applied. `anc web` also returns
/// it for a target it cannot audit or a check the deadline cut short.
pub const EXIT_COULD_NOT_CHECK: i32 = 3;

/// The exit table, as `--help` and the README print it.
pub const EXIT_TABLE: &str = exit_table!();

/// `one` when `n` is 1, else `many`.
pub fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}
