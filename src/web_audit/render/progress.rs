//! The stderr narration a run prints on a terminal.

use std::io::IsTerminal;

use super::rows::terminal_safe;
use crate::web_audit::engine::ProgressSink;
use crate::web_audit::registry::CHECKS;
use crate::web_audit::scorecard::EngineResult;

/// Whether a run narrates its progress: only on a terminal, never when
/// quieted and never when `NO_COLOR` asks for a plain stream. A piped or
/// redirected run stays silent, so a twenty-five second audit reads as
/// work in progress to a person and as nothing at all to a program.
pub fn progress_enabled(quiet: bool) -> bool {
    !quiet
        && std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}

/// Narrates a run on stderr: the discovered endpoint, then a counter that
/// names the check it just finished.
#[derive(Debug)]
pub struct StderrProgress {
    done: usize,
    total: usize,
}

impl StderrProgress {
    /// A sink counting toward the registry's check total.
    pub fn new() -> Self {
        StderrProgress {
            done: 0,
            total: CHECKS.len(),
        }
    }

    /// End the counter's line when the run stopped short of the total, so what
    /// prints next starts on a line of its own.
    pub fn finish(&self) {
        if self.line_is_open() {
            eprintln!();
        }
    }

    fn line_is_open(&self) -> bool {
        self.done != 0 && self.done != self.total
    }
}

impl Default for StderrProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressSink for StderrProgress {
    fn discovery(&mut self, endpoint: Option<&str>) {
        match endpoint {
            Some(endpoint) => eprintln!("  mcp endpoint: {}", terminal_safe(endpoint)),
            None => eprintln!("  mcp endpoint: none discovered"),
        }
    }

    fn result(&mut self, result: &EngineResult) {
        self.done += 1;
        eprint!("\r  {}/{} {:<40}", self.done, self.total, result.check.id);
        if self.done == self.total {
            eprintln!();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_run_that_stopped_short_leaves_the_counter_line_open() {
        let line_is_open = |done, total| StderrProgress { done, total }.line_is_open();
        assert!(line_is_open(3, 68));
        assert!(!line_is_open(0, 68));
        assert!(!line_is_open(68, 68));
    }
}
