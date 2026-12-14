//! The text report: the verdict, the failing rows with their fixes, then
//! what could not be checked, advisories, and the passing rows; and the
//! one-line `--check` form.

use std::fmt::Write as _;

use super::exit::{
    EXIT_CLEAN, EXIT_FAILURES, EXIT_WARNINGS, exit_code, exit_reason, is_miss, plural,
};
use super::rows::{terminal_safe, write_row, write_section};
use crate::color::{paint, status_style};
use crate::web_audit::engine::discovery_documents::card_suffix_url;
use crate::web_audit::engine::{RunReport, Unported};
use crate::web_audit::registry::{
    HandlerBinding, MCP_DISCOVERY, REGISTRY_VERSION, SITE_SHA, WebCheckKeyword, check_by_id,
};
use crate::web_audit::scorecard::{ResultRow, RowAdvisory, ScorecardStatus, WebScorecard};
use crate::web_audit::signal::ContractCheck;

/// How the text report renders.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderOptions {
    /// Apply ANSI styling to status prefixes.
    pub color: bool,
    /// Drop the score note and the advisory, passing and inapplicable
    /// sections entirely.
    pub quiet: bool,
    /// List passing and inapplicable rows instead of counting them, and
    /// state the contract check's result.
    pub verbose: bool,
    /// What the run learned about its contract against anc.dev's, when it
    /// asked: a quiet run sends no read.
    pub contract: Option<ContractCheck>,
}

/// What the two scores measure, in anc.dev's words: the result page's
/// score note, which opens with `RELATIVE_SUBLABEL` from the site's
/// `summary-labels.ts`.
const SCORE_NOTE: &str = "relative to the checks that apply to this site; global measures it against a maximally agent-ready site.";
/// Aligns the score note under the score values, past `Score: `.
const SCORE_NOTE_INDENT: &str = "       ";

/// The note a passing row carries about how it passed, the site's
/// `row-notes.ts`. A superseded pass names what to move to, which depends
/// on what the row's check scored: an ARD manifest found only at the legacy
/// location names the current one, and a SEP-1649 card names where SEP-2127
/// puts the card, from the scorecard's endpoint when it recorded one.
pub fn advisory_note(row: &ResultRow, endpoint: Option<&str>) -> Option<String> {
    match row.advisory? {
        RowAdvisory::RepresentativeQueries => Some(
            "An entry does not carry the 2 to 5 representativeQueries ARD v0.91 recommends, the requests a registry indexes it under."
                .to_string(),
        ),
        RowAdvisory::Superseded
            if check_by_id(&row.id).is_some_and(|c| c.handler == HandlerBinding::ArdManifest) =>
        {
            Some(format!(
                "Found only at the legacy location. ARD v0.91 publishes the manifest at {}, where every ARD consumer looks.",
                MCP_DISCOVERY.ard
            ))
        }
        RowAdvisory::Superseded => {
            let suffix = MCP_DISCOVERY.card_suffix;
            let card = endpoint.filter(|e| url::Url::parse(e).is_ok()).map_or_else(
                || format!("<endpoint>{suffix}"),
                |e| card_suffix_url(e, suffix),
            );
            Some(format!(
                "Superseded shape (SEP-1649). SEP-2127 moves the card to {card}, listed in {}.",
                MCP_DISCOVERY.ard
            ))
        }
    }
}

/// The note that a score is not comparable with anc.dev, when any handler
/// or rule the run needed is unported.
pub fn non_comparable_note(unported: &[Unported]) -> Option<String> {
    if unported.is_empty() {
        return None;
    }
    let mut kinds: Vec<&str> = unported.iter().map(|u| u.kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let ids: Vec<&str> = unported.iter().map(|u| u.check_id).collect();
    Some(format!(
        "score not comparable with anc.dev: unported handler {} `{}`; skipped {}",
        plural(kinds.len(), "kind", "kinds"),
        kinds.join("`, `"),
        ids.join(", ")
    ))
}

/// The header naming the target and the registry the run was scored with.
fn write_header(out: &mut String, scorecard: &WebScorecard) {
    let _ = writeln!(out, "anc web {}", scorecard.target_url);
    let _ = writeln!(
        out,
        "  registry v{REGISTRY_VERSION} (anc.dev {}) · spec {} · site type: {} · mcp endpoint: {}",
        &SITE_SHA[..7],
        scorecard.spec_version,
        scorecard.site_type.map_or("any", |t| match t {
            crate::web_audit::scorecard::DeclaredSiteType::Content => "content",
            crate::web_audit::scorecard::DeclaredSiteType::Api => "api",
        }),
        terminal_safe(scorecard.mcp_endpoint.as_deref().unwrap_or("none"))
    );
}

/// Render the full text report: verdict first, then failing rows with
/// their fixes, then warnings, then what could not be checked, then the
/// passing and inapplicable rows as counts. Inside each section the MCP
/// rows gather under their protocol lanes.
pub fn format_text(report: &RunReport, opts: RenderOptions) -> String {
    let scorecard = &report.scorecard;
    let rows = &scorecard.results;
    let code = exit_code(rows);
    let mut out = String::new();
    write_header(&mut out, scorecard);
    if opts.verbose
        && let Some(contract) = opts.contract
    {
        let _ = writeln!(out, "  anc.dev contract: {contract}");
    }
    out.push('\n');

    let verdict = match code {
        EXIT_CLEAN => "PASS",
        EXIT_WARNINGS => "WARN",
        EXIT_FAILURES => "FAIL",
        _ => "ERR ",
    };
    let painted = paint(status_style(verdict, opts.color), verdict.trim());
    let _ = writeln!(out, "Verdict: {painted}: {}", exit_reason(code, rows));
    let _ = writeln!(
        out,
        "Score: {} relative · {} global · {} of {} applicable checks passed",
        scorecard.score.relative,
        scorecard.score.global,
        scorecard.summary.pass,
        rows.iter()
            .filter(|r| !matches!(r.status, ScorecardStatus::NA | ScorecardStatus::Skip))
            .count()
    );
    if !opts.quiet {
        let _ = writeln!(out, "{SCORE_NOTE_INDENT}{SCORE_NOTE}");
    }
    if let Some(note) = non_comparable_note(&report.unported) {
        let _ = writeln!(out, "Note: {note}");
    }
    if let Some(note) = opts.contract.and_then(ContractCheck::note) {
        let _ = writeln!(out, "Note: {note}");
    }
    if !report.complete {
        let _ = writeln!(
            out,
            "Note: the run hit its deadline; rows marked SKIP were not probed"
        );
    }

    let failures: Vec<&ResultRow> = rows
        .iter()
        .filter(|r| is_miss(r) && r.keyword == WebCheckKeyword::Must)
        .collect();
    let warnings: Vec<&ResultRow> = rows
        .iter()
        .filter(|r| is_miss(r) && r.keyword != WebCheckKeyword::Must)
        .collect();
    let unchecked: Vec<&ResultRow> = rows
        .iter()
        .filter(|r| matches!(r.status, ScorecardStatus::Error | ScorecardStatus::Skip))
        .collect();
    let passed: Vec<&ResultRow> = rows
        .iter()
        .filter(|r| r.status == ScorecardStatus::Pass)
        .collect();
    let inapplicable: Vec<&ResultRow> = rows
        .iter()
        .filter(|r| r.status == ScorecardStatus::NA)
        .collect();

    let with_fix = |out: &mut String, row: &ResultRow, indent: &str| {
        write_row(out, row, indent, opts.color, true);
    };
    let plain = |out: &mut String, row: &ResultRow, indent: &str| {
        write_row(out, row, indent, opts.color, false);
    };
    if !failures.is_empty() {
        let _ = writeln!(out, "\nFailures ({} MUST):", failures.len());
        write_section(&mut out, &failures, rows, with_fix);
    }
    if !warnings.is_empty() {
        let _ = writeln!(out, "\nWarnings ({} SHOULD or MAY):", warnings.len());
        write_section(&mut out, &warnings, rows, with_fix);
    }
    if !unchecked.is_empty() {
        let _ = writeln!(out, "\nCould not check ({}):", unchecked.len());
        write_section(&mut out, &unchecked, rows, plain);
    }
    if !opts.quiet {
        let endpoint = scorecard.mcp_endpoint.as_deref();
        let advised: Vec<&ResultRow> = passed
            .iter()
            .copied()
            .filter(|row| advisory_note(row, endpoint).is_some())
            .collect();
        if !advised.is_empty() {
            let _ = writeln!(out, "\nAdvisories ({}):", advised.len());
            write_section(&mut out, &advised, rows, |out, row, indent| {
                plain(out, row, indent);
                if let Some(note) = advisory_note(row, endpoint) {
                    let _ = writeln!(out, "{indent}       Note: {}", terminal_safe(&note));
                }
            });
        }
        if opts.verbose {
            let _ = writeln!(out, "\nPassed ({}):", passed.len());
            write_section(&mut out, &passed, rows, plain);
            let _ = writeln!(out, "\nNot applicable ({}):", inapplicable.len());
            write_section(&mut out, &inapplicable, rows, plain);
        } else {
            let _ = writeln!(
                out,
                "\nPassed: {} checks · not applicable: {} (run with --verbose to list them)",
                passed.len(),
                inapplicable.len()
            );
        }
    }
    let _ = writeln!(out, "\nexit {code}: {}", exit_reason(code, rows));
    out
}

/// The one-line `--check` form: id, status and the evidence line, tab
/// separated, as the site runner prints it.
pub fn format_check(row: &ResultRow) -> String {
    format!(
        "{}\t{}\t{}\n",
        row.id,
        row.status.as_str(),
        row.evidence
            .as_deref()
            .unwrap_or("")
            .lines()
            .map(terminal_safe)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_audit::render::test_rows::row;

    #[test]
    fn a_superseded_card_names_where_sep_2127_puts_the_card() {
        let plain = row(
            "mcp-server-card",
            WebCheckKeyword::Should,
            ScorecardStatus::Pass,
        );
        assert_eq!(advisory_note(&plain, Some("https://x.test/mcp")), None);
        let advised = ResultRow {
            advisory: Some(RowAdvisory::Superseded),
            ..plain
        };
        assert_eq!(
            advisory_note(&advised, Some("https://x.test/mcp/?a=1")),
            Some(format!(
                "Superseded shape (SEP-1649). SEP-2127 moves the card to https://x.test/mcp{}, listed in {}.",
                MCP_DISCOVERY.card_suffix, MCP_DISCOVERY.ard
            ))
        );
        assert_eq!(
            advisory_note(&advised, None),
            Some(format!(
                "Superseded shape (SEP-1649). SEP-2127 moves the card to <endpoint>{}, listed in {}.",
                MCP_DISCOVERY.card_suffix, MCP_DISCOVERY.ard
            ))
        );
    }

    #[test]
    fn an_ard_pass_names_the_current_location_or_the_query_count() {
        let legacy = ResultRow {
            advisory: Some(RowAdvisory::Superseded),
            ..row("ard", WebCheckKeyword::May, ScorecardStatus::Pass)
        };
        assert_eq!(
            advisory_note(&legacy, None),
            Some(format!(
                "Found only at the legacy location. ARD v0.91 publishes the manifest at {}, where every ARD consumer looks.",
                MCP_DISCOVERY.ard
            ))
        );
        let short = ResultRow {
            advisory: Some(RowAdvisory::RepresentativeQueries),
            ..legacy
        };
        assert_eq!(
            advisory_note(&short, None).as_deref(),
            Some(
                "An entry does not carry the 2 to 5 representativeQueries ARD v0.91 recommends, the requests a registry indexes it under."
            )
        );
    }

    #[test]
    fn the_check_line_is_tab_separated() {
        let mut r = row("robots", WebCheckKeyword::Should, ScorecardStatus::Pass);
        assert_eq!(format_check(&r), "robots\tpass\tevidence for robots\n");
        r.evidence = Some("a\u{1b}[31m\nnext: forged".to_string());
        assert_eq!(
            format_check(&r),
            "robots\tpass\ta\u{fffd}[31m next: forged\n"
        );
        r.evidence = None;
        assert_eq!(format_check(&r), "robots\tpass\t\n");
    }

    #[test]
    fn the_non_comparable_note_names_kinds_and_ids() {
        assert_eq!(non_comparable_note(&[]), None);
        let note = non_comparable_note(&[
            Unported {
                check_id: "robots",
                kind: "http",
            },
            Unported {
                check_id: "llms-txt",
                kind: "http",
            },
        ])
        .unwrap();
        assert_eq!(
            note,
            "score not comparable with anc.dev: unported handler kind `http`; skipped robots, llms-txt"
        );
    }
}
