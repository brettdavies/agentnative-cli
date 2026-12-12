//! Whether a single-letter flag means what an audit asks for.
//!
//! One letter names different flags in different tools: `-v` is
//! `--verbose` in curl and `--version` in claude, `-q` is `--quiet` in fd
//! and `--disable` in curl. A single letter an audit accepts counts only
//! when its own definition means what the audit asks for: the definition
//! also declares a long name the audit accepts, or its description names
//! the meaning. A name of two or more characters (`-vv`, `--force`) counts
//! as declared.

use std::borrow::Cow;

use crate::runner::HelpOutput;
use crate::runner::help_probe::{Flag, FlagMatch, is_single_letter};

/// What an audit asks of a single letter it accepts.
pub(crate) struct Meaning {
    /// What the audit asks for, as a deny names it: "`-v` ... does not mean
    /// {what}".
    pub what: &'static str,
    /// Long names beyond the audit's own that give a letter on the same
    /// definition this meaning (`-n, --lines` for a limit).
    pub long_names: &'static [&'static str],
    /// Words and phrases that name the meaning in a description, matched
    /// as whole words and without case. A [`GAP`] in a phrase matches up to
    /// two words, so only a meaning whose phrases hold one reads past
    /// consecutive words.
    pub words: &'static [&'static str],
}

/// Marks where a phrase lets up to [`GAP_WORDS`] words in: `print … version`
/// matches "print the current version".
pub(crate) const GAP: char = '…';

const GAP_WORDS: usize = 2;

impl Meaning {
    /// Whether `flag`'s definition means this, given the audit's accepted
    /// `names`.
    fn is_meant_by(&self, flag: &Flag, names: &[&str]) -> bool {
        names
            .iter()
            .chain(self.long_names)
            .any(|name| !is_single_letter(name) && flag.declares(name).is_some())
            || names_any(flag.description(), self.words)
    }
}

/// The spelling `flag` counts by for an audit that accepts `names`: the
/// first of `names` it declares, unless that is a single letter its
/// definition does not give `meaning`.
pub(crate) fn accepts<'f>(flag: &'f Flag, names: &[&str], meaning: &Meaning) -> Option<&'f str> {
    let spelling = flag.declares_any(names)?;
    (!is_single_letter(spelling) || meaning.is_meant_by(flag, names)).then_some(spelling)
}

/// The first flag, in help order, that counts for an audit that accepts
/// `names`.
pub(crate) fn find<'h>(
    help: &'h HelpOutput,
    names: &[&str],
    meaning: &Meaning,
) -> Option<FlagMatch<'h>> {
    help.flags()
        .iter()
        .find_map(|flag| accepts(flag, names, meaning).map(|spelling| FlagMatch { flag, spelling }))
}

/// The first flag, in help order, that declares one of `names` and whose own
/// description says `meaning`, for a long name that does not say what it does
/// by itself: `--confirm` skips the prompt in one tool and asks in another.
pub(crate) fn find_described<'h>(
    help: &'h HelpOutput,
    names: &[&str],
    meaning: &Meaning,
) -> Option<FlagMatch<'h>> {
    help.flags().iter().find_map(|flag| {
        let spelling = flag.declares_any(names)?;
        names_any(flag.description(), meaning.words).then_some(FlagMatch { flag, spelling })
    })
}

/// When `help` declares one of `names` whose description does not say
/// `meaning`: the name, its definition, and that it does not count.
pub(crate) fn undescribed_note(
    help: &HelpOutput,
    names: &[&str],
    meaning: &Meaning,
) -> Option<String> {
    help.flags().iter().find_map(|flag| {
        let spelling = flag.declares_any(names)?;
        (!names_any(flag.description(), meaning.words))
            .then(|| does_not_mean(spelling, flag, meaning))
    })
}

/// When `help` declares a single letter from `names` whose definition does
/// not give `meaning`: the letter, its definition, and that it does not
/// count.
pub(crate) fn rejected_note(
    help: &HelpOutput,
    names: &[&str],
    meaning: &Meaning,
) -> Option<String> {
    help.flags().iter().find_map(|flag| {
        let letter = names
            .iter()
            .filter(|name| is_single_letter(name))
            .find_map(|name| flag.declares(name))?;
        (!meaning.is_meant_by(flag, names)).then(|| does_not_mean(letter, flag, meaning))
    })
}

fn does_not_mean(name: &str, flag: &Flag, meaning: &Meaning) -> String {
    format!(
        "`{name}` is declared, but its definition (`{}`) does not mean {}.",
        first_sentence(&flag.definition()),
        meaning.what
    )
}

/// [`HelpOutput::dash_rule_note`] and [`rejected_note`], each that applies,
/// joined by a space.
pub(crate) fn notes(help: &HelpOutput, names: &[&str], meaning: &Meaning) -> Option<String> {
    let notes: Vec<String> = [
        help.dash_rule_note(names),
        rejected_note(help, names, meaning),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// `message`, closed with [`notes`] when any apply.
pub(crate) fn noting(
    help: &HelpOutput,
    names: &[&str],
    meaning: &Meaning,
    message: &str,
) -> String {
    match notes(help, names, meaning) {
        Some(notes) => format!("{message} {notes}"),
        None => message.to_string(),
    }
}

/// `definition` up to the end of its first sentence, marked ` …` where
/// more follows, so a deny quotes a long description by its opening.
pub(crate) fn first_sentence(definition: &str) -> Cow<'_, str> {
    match definition.find(". ") {
        Some(end) => Cow::Owned(format!("{} …", &definition[..=end])),
        None => Cow::Borrowed(definition),
    }
}

/// Whether `text` holds any of `phrases` as whole words, without case, with
/// up to [`GAP_WORDS`] words where a phrase has a [`GAP`].
pub(crate) fn names_any(text: &str, phrases: &[&str]) -> bool {
    let said = words(text);
    phrases
        .iter()
        .filter_map(|phrase| parts(phrase))
        .any(|parts| (0..said.len()).any(|start| starts_with_parts(&said[start..], &parts)))
}

/// Whether `text` opens with any of `phrases`, matched as [`names_any`]
/// matches them.
pub(crate) fn opens_with_any(text: &str, phrases: &[&str]) -> bool {
    let said = words(text);
    phrases
        .iter()
        .filter_map(|phrase| parts(phrase))
        .any(|parts| starts_with_parts(&said, &parts))
}

/// The words of each part of `phrase` between its [`GAP`]s; `None` when a
/// part holds no word.
fn parts(phrase: &str) -> Option<Vec<Vec<String>>> {
    let parts: Vec<Vec<String>> = phrase.split(GAP).map(words).collect();
    (!parts.iter().any(Vec::is_empty)).then_some(parts)
}

/// Whether `said` opens with `parts` in order, each part after the first
/// following the one before it within [`GAP_WORDS`] words.
fn starts_with_parts(said: &[String], parts: &[Vec<String>]) -> bool {
    let Some((part, rest)) = parts.split_first() else {
        return true;
    };
    said.starts_with(part)
        && (rest.is_empty()
            || (0..=GAP_WORDS).any(|gap| {
                said.get(part.len() + gap..)
                    .is_some_and(|after| starts_with_parts(after, rest))
            }))
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &["--verbose", "-v", "-vv"];

    const MEANING: Meaning = Meaning {
        what: "verbose",
        long_names: &["--loud"],
        words: &["verbosity", "log level"],
    };

    fn found(help: &str) -> Option<String> {
        let help = HelpOutput::from_raw(help);
        find(&help, NAMES, &MEANING).map(|hit| hit.spelling.to_string())
    }

    fn note(help: &str) -> Option<String> {
        rejected_note(&HelpOutput::from_raw(help), NAMES, &MEANING)
    }

    #[test]
    fn a_letter_beside_an_accepted_long_name_counts() {
        assert_eq!(
            found("Options:\n  -v, --verbose    Talk more.\n").as_deref(),
            Some("--verbose")
        );
        assert_eq!(
            found("Options:\n  -v, --loud    Talk more.\n").as_deref(),
            Some("-v")
        );
    }

    #[test]
    fn a_letter_whose_description_names_the_meaning_counts() {
        assert_eq!(
            found("Options:\n  -v    Increase verbosity.\n").as_deref(),
            Some("-v")
        );
        assert_eq!(
            found("Options:\n  -v <N>    Set the log level.\n").as_deref(),
            Some("-v")
        );
    }

    #[test]
    fn a_meaning_word_counts_only_whole() {
        assert_eq!(
            found("Options:\n  -v    Show verbosityless output.\n"),
            None
        );
        assert_eq!(
            found("Options:\n  -v    Set the log-level.\n").as_deref(),
            Some("-v")
        );
    }

    /// A meaning whose phrases hold no gap matches as it always has: only
    /// consecutive words.
    #[test]
    fn a_phrase_without_a_gap_still_needs_consecutive_words() {
        assert_eq!(
            found("Options:\n  -v <N>    Set the log output level.\n"),
            None
        );
        assert!(!names_any("Set the log output level.", MEANING.words));
        assert!(names_any("Set the log level.", MEANING.words));
    }

    #[test]
    fn a_gap_lets_in_up_to_two_words() {
        let phrases = &["print … version"];
        assert!(names_any("Print version", phrases));
        assert!(names_any("Print the version", phrases));
        assert!(names_any("Print the current version", phrases));
        assert!(!names_any("Print the very current version", phrases));
        assert!(!names_any("version, then print", phrases));
        assert!(!names_any("Print the versions", phrases));
    }

    #[test]
    fn an_opening_phrase_matches_only_at_the_start() {
        let phrases = &["output", "suppress … output"];
        assert!(opens_with_any(
            "Output JSON with the specified fields",
            phrases
        ));
        assert!(opens_with_any("suppress all output", phrases));
        assert!(!opens_with_any(
            "Filter JSON output using a jq expression",
            phrases
        ));
        assert!(!opens_with_any(
            "If set, don't output the JSON result",
            phrases
        ));
        assert!(!opens_with_any("Outputs", &["output"]));
    }

    #[test]
    fn a_letter_whose_definition_means_something_else_does_not_count() {
        let help = "Options:\n  -v, --version     Print version.\n  -h, --help        Show help.\n";
        assert_eq!(found(help), None);
        assert_eq!(
            note(help).as_deref(),
            Some(
                "`-v` is declared, but its definition (`-v, --version  Print version.`) does not mean verbose."
            )
        );
    }

    #[test]
    fn a_lone_letter_with_no_description_does_not_count() {
        let help = "Options:\n  -v\n  -h, --help    Show help.\n";
        assert_eq!(found(help), None);
        assert_eq!(
            note(help).as_deref(),
            Some("`-v` is declared, but its definition (`-v`) does not mean verbose.")
        );
    }

    #[test]
    fn a_longer_short_name_counts_as_declared() {
        assert_eq!(
            found("Options:\n  -vv    Print version.\n").as_deref(),
            Some("-vv")
        );
    }

    #[test]
    fn a_later_definition_that_counts_wins_over_an_earlier_letter() {
        let help = "Options:\n  -v, --version    Print version.\n      --verbose    Talk more.\n";
        assert_eq!(found(help).as_deref(), Some("--verbose"));
    }

    #[test]
    fn a_note_quotes_a_long_description_by_its_first_sentence() {
        // rg 15.1's `-v`.
        let help = "OPTIONS:\n    -v, --invert-match\n        This flag inverts matching. That is, instead of printing lines that\n        match, ripgrep will print lines that don't match.\n";
        assert_eq!(
            note(help).as_deref(),
            Some(
                "`-v` is declared, but its definition (`-v, --invert-match  This flag inverts \
                 matching. …`) does not mean verbose."
            )
        );
    }

    #[test]
    fn the_definition_collapses_column_gaps() {
        let help = HelpOutput::from_raw(
            "Flags:\n    -v    --version            Print the current version\n",
        );
        assert_eq!(
            help.flags()[0].definition(),
            "-v --version  Print the current version"
        );
    }
}
