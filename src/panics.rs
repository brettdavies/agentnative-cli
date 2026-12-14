//! What a panic says, and the test-only way to cause one.

use std::any::Any;
use std::backtrace::{Backtrace, BacktraceStatus};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Each panic's message and where it was raised, newest last.
static LOCATIONS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Whether the hook also prints each panic as it happens.
static PRINT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The last panic raised on this thread, so a `catch_unwind` here reads its own
    /// even when another panic carries the same message, as every `unwrap` on a
    /// `None` does.
    static RAISED_HERE: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// The path a bug report shows, which is public. A dependency's is absolute, and
/// so is this crate's in a `cargo install`, and those hold the builder's home
/// directory, so they keep only the crate's directory onward; a checkout's is
/// relative already. The standard library's is `/rustc/<commit>/` and then its
/// own path, whose separators are `\` when it was built for Windows, so no
/// `Path` splits it and Windows does not count it as absolute.
fn reported(file: &str) -> Cow<'_, str> {
    let path = Path::new(file);
    let parts: Vec<Cow<'_, str>> = if file.starts_with("/rustc/") {
        file.split(['/', '\\']).map(Cow::from).collect()
    } else if path.is_absolute() {
        path.components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect()
    } else {
        return file.into();
    };
    match parts.iter().rposition(|part| part == "src") {
        Some(src) if src >= 2 => parts[src - 1..].join("/").into(),
        _ => parts
            .last()
            .map_or(file.into(), |name| name.to_string().into()),
    }
}

/// Keep each panic's location for [`describe`]. `print` also prints each panic as
/// it happens; without it, stderr can carry a JSON envelope alone.
pub fn keep_locations(print: bool) {
    PRINT.store(print, Ordering::Relaxed);
    std::panic::set_hook(Box::new(|info| {
        let message = panic_message(info.payload());
        let location = info
            .location()
            .map(|at| format!("{}:{}", reported(at.file()), at.line()));
        if let Some(location) = &location {
            RAISED_HERE.set(Some((message.clone(), location.clone())));
            LOCATIONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((message.clone(), location.clone()));
        }
        if PRINT.load(Ordering::Relaxed) {
            print_panic(&message, location.as_deref());
        }
    }));
}

/// The default hook's report, from the location [`reported`] trimmed: the default
/// hook prints the raw one, and this output is what a bug report asks for.
fn print_panic(message: &str, location: Option<&str>) {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("<unnamed>");
    let at = location.map(|at| format!(" at {at}")).unwrap_or_default();
    eprintln!("thread '{name}' panicked{at}:\n{message}");
    let backtrace = Backtrace::capture();
    if backtrace.status() == BacktraceStatus::Captured {
        eprintln!("stack backtrace:\n{backtrace}");
    }
}

/// Have the hook [`keep_locations`] set print each panic as it happens.
pub fn print_panics() {
    PRINT.store(true, Ordering::Relaxed);
}

/// A panic's message and, when [`keep_locations`] saw it, where it was raised. This
/// thread's own last panic comes first; the process-wide list, found by message,
/// covers a panic re-raised from another thread, which keeps only its message.
pub fn describe(payload: &(dyn Any + Send)) -> String {
    let message = panic_message(payload);
    let here = RAISED_HERE.with_borrow_mut(|raised| raised.take_if(|(said, _)| *said == message));
    let location = here.map(|(_, at)| at).or_else(|| {
        let locations = LOCATIONS.lock().unwrap_or_else(|e| e.into_inner());
        let found = locations.iter().rev().find(|(said, _)| *said == message);
        found.map(|(_, at)| at.clone())
    });
    match location {
        Some(at) => format!("{message} ({at})"),
        None => message,
    }
}

/// A joined thread's result, its panic going on up rather than reading as an
/// answer.
pub fn raise<T>(joined: std::thread::Result<T>) -> T {
    joined.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The message a panic carried, from the payload `catch_unwind` returns.
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "a panic with no message".to_string())
}

/// Panics when `ANC_PANIC_PROBE` names `site`: `run` for the top of a run, a web
/// check's id for its handler, or an audit's id. The test profile always unwinds,
/// so this is how a release-profile build shows what a panic does.
#[cfg(feature = "panic-probe")]
pub fn probe(site: &str) {
    if std::env::var("ANC_PANIC_PROBE").is_ok_and(|named| named == site) {
        panic!("panic probe in {site}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_keeps_this_crates_path_and_only_the_name_of_an_absolute_one() {
        assert_eq!(reported("src/web_audit/pool.rs"), "src/web_audit/pool.rs");
        let home = std::env::temp_dir()
            .join("registry")
            .join("flate2")
            .join("gz.rs");
        assert_eq!(reported(&home.to_string_lossy()), "gz.rs");
    }

    #[test]
    fn a_report_names_the_crate_of_an_absolute_path_and_no_more_of_it() {
        let home = std::env::temp_dir();
        let cases = [
            ("registry", "index", "ureq-3.5.0", "ureq-3.5.0/src/lib.rs"),
            (
                "registry",
                "index",
                "agentnative-0.7.0",
                "agentnative-0.7.0/src/lib.rs",
            ),
        ];
        for (a, b, krate, reports) in cases {
            let path = home.join(a).join("src").join(b).join(krate).join("src");
            let path = path.join("lib.rs");
            assert_eq!(reported(&path.to_string_lossy()), reports, "{path:?}");
        }
    }

    #[test]
    fn a_report_names_std_from_its_crate_whichever_separator_its_build_used() {
        let unix = "/rustc/ac68faa20c58cbccd01ee7208bf3b6e93a7d7f96/library/core/src/time.rs";
        let windows = r"/rustc/ac68faa20c58cbccd01ee7208bf3b6e93a7d7f96\library\core\src\time.rs";
        assert_eq!(reported(unix), "core/src/time.rs");
        assert_eq!(reported(windows), "core/src/time.rs");
    }
}
