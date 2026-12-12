//! Whether an option definition in a help provides a capability an agent
//! needs, under any name.
//!
//! A definition provides a capability when it declares one of the
//! capability's canonical names, or when the first sentence of its
//! description opens with one of the capability's phrases, names what the
//! capability names, and holds none of its exclusions. The phrase has to open
//! the sentence: matched anywhere, it credits gh 2.106.1's
//! `-q, --jq expression  Filter JSON output using a jq expression` and rclone
//! 1.76.1's `--no-output  If set, don't output the JSON result`.

use crate::audits::behavioral::flag_meaning::opens_with_any;
use crate::audits::behavioral::output_flags;
use crate::runner::HelpOutput;
use crate::runner::help_probe::Flag;

/// What declaring a canonical name says about a definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByName {
    /// The name alone does not provide the capability.
    Not,
    /// It provides the capability, and is not the conventional spelling.
    Capability,
    /// It provides the capability under the conventional spelling.
    Spelling,
}

/// One capability, and how a help definition shows it.
pub(crate) struct Capability {
    /// The canonical names, in the order evidence lists them.
    pub names: &'static [&'static [&'static str]],
    /// What declaring `name`, one of [`Capability::names`], says about the
    /// definition.
    pub by_name: fn(&Flag, &str) -> ByName,
    /// What a description's first sentence opens with when it says the
    /// definition provides the capability.
    pub opening: &'static [&'static str],
    /// What that sentence names as a word, beside its opening.
    pub named: &'static [&'static str],
    /// Words that mark a sentence about something else.
    pub excluded: &'static [&'static str],
}

/// P2's machine-readable output. The canonical names are the ones
/// `output_flags::declared` reads.
pub(crate) const JSON_OUTPUT: Capability = Capability {
    names: &[
        output_flags::VALUE_FLAGS,
        output_flags::NAMED_VALUE_FLAGS,
        output_flags::JSON_ALIASES,
    ],
    by_name: output_flags::by_name,
    opening: &[
        "output",
        "outputs",
        "print",
        "prints",
        "emit",
        "emits",
        "display",
        "displays",
        "json output",
        "json format",
        "json mode",
        "jsonl output",
        "jsonl format",
        "jsonl mode",
        "ndjson output",
        "ndjson format",
        "ndjson mode",
    ],
    named: &["json", "jsonl", "ndjson", "json lines"],
    excluded: &["log", "logs", "logging"],
};

/// How a definition provides a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Credit {
    /// By a canonical name; `spelled` when that name is the conventional
    /// spelling.
    Named { spelled: bool },
    /// By what its description says, under another name.
    Described,
}

/// A definition that provides a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Credited<'h> {
    pub flag: &'h Flag,
    /// The canonical name it declares as the help spells it, or the flag's
    /// own name when it provides the capability by its description.
    pub spelling: &'h str,
    pub credit: Credit,
}

impl Capability {
    /// Every definition in `help` that provides this capability, in help
    /// order.
    pub fn credited<'h>(&self, help: &'h HelpOutput) -> Vec<Credited<'h>> {
        help.flags()
            .iter()
            .filter_map(|flag| self.credit(flag))
            .collect()
    }

    fn credit<'f>(&self, flag: &'f Flag) -> Option<Credited<'f>> {
        let named = self.names.iter().copied().flatten().find_map(|name| {
            let spelling = flag.declares(name)?;
            match (self.by_name)(flag, name) {
                ByName::Not => None,
                ByName::Capability => Some((spelling, false)),
                ByName::Spelling => Some((spelling, true)),
            }
        });
        match named {
            Some((spelling, spelled)) => Some(Credited {
                flag,
                spelling,
                credit: Credit::Named { spelled },
            }),
            None => self.describes(flag.description()).then(|| Credited {
                flag,
                spelling: flag.name(),
                credit: Credit::Described,
            }),
        }
    }

    /// Whether the first sentence of `description` says it provides this
    /// capability.
    pub fn describes(&self, description: &str) -> bool {
        let sentence = first_sentence(description);
        opens_with_any(sentence, self.opening)
            && names_word(sentence, self.named)
            && !names_word(sentence, self.excluded)
    }
}

/// `description` up to the first `;`, or the first `.` that ends a sentence
/// rather than sits in a word (`package.json`, `v1.2`).
pub(crate) fn first_sentence(description: &str) -> &str {
    let bytes = description.as_bytes();
    let end = description
        .char_indices()
        .find(|&(i, c)| {
            c == ';' || (c == '.' && bytes.get(i + 1).is_none_or(u8::is_ascii_whitespace))
        })
        .map_or(description.len(), |(i, _)| i);
    description[..end].trim()
}

/// Whether `sentence` holds any of `phrases` as whole words, without case. A
/// word that directly follows a `.` is a file name's extension, so
/// `package.json` names no format.
fn names_word(sentence: &str, phrases: &[&str]) -> bool {
    let mut said: Vec<(bool, String)> = Vec::new();
    let mut after_dot = false;
    for piece in sentence.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let word: String = piece.chars().take_while(|c| c.is_alphanumeric()).collect();
        if !word.is_empty() {
            said.push((after_dot, word.to_lowercase()));
        }
        after_dot = piece.ends_with('.');
    }
    phrases.iter().any(|phrase| {
        let wanted: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
        !wanted.is_empty()
            && said.windows(wanted.len()).any(|window| {
                !window[0].0
                    && window
                        .iter()
                        .zip(&wanted)
                        .all(|((_, said), want)| said == want)
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::HelpOutput;

    /// A real definition, the tool it came from, and how it provides JSON
    /// output: `Some(Credit)`, or `None` when it does not.
    const COUNTER_TABLE: &[(&str, &str, Option<Credit>)] = &[
        (
            "gh 2.107.0 pr list",
            "      --json fields          Output JSON with the specified fields\n",
            Some(Credit::Described),
        ),
        (
            "dust 1.2.8",
            "  -j, --output-json\n          Output the directory tree as json to the current directory\n",
            Some(Credit::Described),
        ),
        (
            "gitleaks 8.30.1 git",
            "  -f, --report-format string          output format (json, csv, junit, sarif, template)\n",
            Some(Credit::Described),
        ),
        (
            "git-cliff 2.14.2",
            "  -x, --context\n          Prints changelog context as JSON\n",
            Some(Credit::Described),
        ),
        (
            "sqlite-utils 4.2.2 query",
            "  --nl                        Output newline-delimited JSON\n",
            Some(Credit::Described),
        ),
        (
            "xr 4.10.0 schema",
            "      --all\n          Output all schemas as a single JSON document\n",
            Some(Credit::Described),
        ),
        (
            "gh 2.107.0 project close",
            "      --format string       Output format: {json}\n",
            Some(Credit::Named { spelled: true }),
        ),
        (
            "curl 8.23.0: an --output that names a file",
            " -o, --output <file>        Write to file instead of stdout\n",
            Some(Credit::Named { spelled: false }),
        ),
        (
            "gh 2.107.0 workflow run: a --json that takes =true|false, and reads input",
            "      --json[=true|false]     Read workflow inputs as JSON via STDIN\n",
            None,
        ),
        (
            "gh 2.107.0 pr list: filters output another flag selected",
            "  -q, --jq expression        Filter JSON output using a jq expression\n",
            None,
        ),
        (
            "gh 2.107.0 pr list: formats output another flag selected",
            "  -t, --template string      Format JSON output using a Go template; see \"gh help formatting\"\n",
            None,
        ),
        (
            "rclone 1.76.1 rc: turns output off",
            "      --no-output            If set, don't output the JSON result\n",
            None,
        ),
        (
            "rclone 1.76.1 rc: reads input",
            "      --json string          Input JSON - use instead of key=value args\n",
            None,
        ),
        (
            "bun 1.4.5 build: writes a file",
            "      --metafile=<val>                            Write a JSON file with metadata about the build\n",
            None,
        ),
        (
            "bun 1.4.5 add: a file name",
            "      --save                                  Save to package.json (true by default)\n",
            None,
        ),
        (
            "cargo-binstall 1.29.0: logs",
            "      --json-output\n          Print logs in json format to be parsable\n",
            None,
        ),
        (
            "jq 1.8.2",
            "  -C, --color-output        colorize JSON output;\n",
            None,
        ),
        (
            "codex 0.177.1 plugin list",
            "      --available\n          Include uninstalled marketplace plugins in the JSON output\n",
            None,
        ),
        (
            "sqlite-utils 4.2.2 insert: the input format",
            "  --nl                      Expect newline-delimited JSON\n",
            None,
        ),
    ];

    fn credit(definition: &str) -> Option<Credit> {
        let help = HelpOutput::from_raw(format!("Options:\n{definition}"));
        match JSON_OUTPUT.credited(&help).as_slice() {
            [] => None,
            [one] => Some(one.credit),
            many => panic!("one definition credited {} times", many.len()),
        }
    }

    #[test]
    fn each_counter_table_line_gets_its_verdict() {
        let misread: Vec<String> = COUNTER_TABLE
            .iter()
            .filter_map(|(tool, definition, expected)| {
                let found = credit(definition);
                (found != *expected).then(|| format!("{tool}: {found:?}, expected {expected:?}"))
            })
            .collect();
        assert!(misread.is_empty(), "{misread:#?}");
    }

    #[test]
    fn a_field_list_json_credits_under_its_own_name_with_no_selector() {
        let help = HelpOutput::from_raw(
            "Options:\n      --json fields          Output JSON with the specified fields\n",
        );
        let credited = JSON_OUTPUT.credited(&help);
        assert_eq!(credited.len(), 1);
        assert_eq!(credited[0].spelling, "--json");
        assert_eq!(credited[0].credit, Credit::Described);
        assert!(output_flags::declared(&help).is_empty());
    }

    #[test]
    fn a_file_extension_names_no_format() {
        assert!(!JSON_OUTPUT.describes("Print package.json fields"));
        assert!(JSON_OUTPUT.describes("Print the fields as JSON"));
    }

    #[test]
    fn the_first_sentence_ends_at_a_semicolon_or_a_period_that_ends_a_sentence() {
        assert_eq!(
            first_sentence("colorize JSON output;"),
            "colorize JSON output"
        );
        assert_eq!(
            first_sentence("Save to package.json (true by default)"),
            "Save to package.json (true by default)"
        );
        assert_eq!(
            first_sentence("Output a table. Pass json for JSON."),
            "Output a table"
        );
        assert!(!JSON_OUTPUT.describes("Output a table. Pass json for JSON."));
    }
}
