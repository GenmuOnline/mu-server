use std::ops::Range;

use crate::console::CommandSpec;

pub(in crate::console) struct Search {
    pub choices: Vec<&'static CommandSpec>,
    pub replace: Range<usize>,
    pub exact: Option<&'static CommandSpec>,
    pub missing: bool,
    pub completes_on_enter: bool,
}

pub(in crate::console) fn search(commands: &'static [CommandSpec], line: &str, cursor: usize) -> Search {
    let cursor = line.floor_char_boundary(cursor.min(line.len()));
    let words = word_ranges(line);
    let start = words.first().map_or(cursor, |word| word.start);
    let exact = matching_command(commands, line, &words, FamilyMatch::Exact);
    let first = words.first().map_or("", |word| &line[word.clone()]);
    let first_word_match = command_words(commands, first);
    let corrected = if exact.is_none() && first_word_match.is_none() {
        matching_command(commands, line, &words, FamilyMatch::OneTypo)
    } else {
        None
    };
    let matched = exact.or(corrected);
    let path_words = if let Some(command) = matched {
        Some(command.name.split_whitespace().count())
    } else {
        let typed = &first[..first.len().min(cursor.saturating_sub(start))];
        first_word_match.or_else(|| command_words(commands, typed))
    };
    let end = if matched.is_some() {
        path_words
            .and_then(|count| words.get(count - 1))
            .map_or(cursor, |word| word.end)
    } else {
        replacement_end(commands, line, &words, cursor, path_words)
    }
    .max(start);
    let replace = start..end;
    let missing = exact.zip(path_words).is_some_and(|(command, count)| {
        let required = command
            .arguments
            .split_whitespace()
            .filter(|word| word.starts_with('<'))
            .count();
        words.len() < count + required
    });
    if let Some(command) = exact.filter(|_| cursor >= end) {
        return Search {
            choices: vec![command],
            replace,
            exact,
            missing,
            completes_on_enter: true,
        };
    }

    let query = line[start..cursor.clamp(start, end)]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let matches = ranked_matches(commands, &query, corrected);
    let completes_on_enter = matches
        .first()
        .is_some_and(|(rank, _)| corrected.is_some() || (!query.is_empty() && rank.completes_on_enter()));
    Search {
        choices: matches.into_iter().map(|(_, command)| command).collect(),
        replace,
        exact,
        missing,
        completes_on_enter,
    }
}

fn replacement_end(
    commands: &[CommandSpec],
    line: &str,
    words: &[Range<usize>],
    cursor: usize,
    path_words: Option<usize>,
) -> usize {
    if let Some(count) = path_words
        && let Some(last) = words.get(count - 1)
        && (last.start < cursor || known_action(commands, line, &words[..count]))
    {
        return last.end;
    }
    word_end(words, cursor)
}

fn ranked_matches(
    commands: &'static [CommandSpec],
    query: &str,
    corrected: Option<&CommandSpec>,
) -> Vec<(Rank, &'static CommandSpec)> {
    let mut matches: Vec<_> = commands
        .iter()
        .filter_map(|command| {
            let priority = if corrected == Some(command) {
                Rank::Exact
            } else {
                rank(command, query)?
            };
            Some((priority, command))
        })
        .collect();
    matches.sort_by_key(|(priority, _)| *priority);
    matches
}

fn word_ranges(line: &str) -> Vec<Range<usize>> {
    line.split_whitespace()
        .scan(0, |offset, word| {
            let start = *offset + line[*offset..].find(word)?;
            *offset = start + word.len();
            Some(start..*offset)
        })
        .collect()
}

fn word_end(words: &[Range<usize>], cursor: usize) -> usize {
    words
        .iter()
        .rfind(|word| word.start < cursor)
        .or_else(|| words.first())
        .map_or(cursor, |word| word.end)
}

fn known_action(commands: &[CommandSpec], line: &str, words: &[Range<usize>]) -> bool {
    let Some((action, prefix)) = words.split_last() else {
        return false;
    };
    commands.iter().any(|command| {
        let mut path = command.name.split_whitespace();
        prefix.iter().all(|word| {
            let typed = line[word.clone()].to_ascii_lowercase();
            path.next().is_some_and(|known| known.starts_with(&typed))
        }) && path
            .next()
            .is_some_and(|known| known.eq_ignore_ascii_case(&line[action.clone()]))
            && path.next().is_none()
    })
}

enum FamilyMatch {
    Exact,
    OneTypo,
}

fn matching_command(
    commands: &'static [CommandSpec],
    line: &str,
    words: &[Range<usize>],
    family_match: FamilyMatch,
) -> Option<&'static CommandSpec> {
    let (family, rest) = words.split_first()?;
    let family = &line[family.clone()];
    commands.iter().find(|command| {
        let mut path = command.name.split_whitespace().peekable();
        let Some(first) = path.next() else {
            return false;
        };
        let family_matches = match family_match {
            FamilyMatch::Exact => first.eq_ignore_ascii_case(family),
            FamilyMatch::OneTypo => path.peek().is_some() && one_typo(&family.to_ascii_lowercase(), first),
        };
        let mut remaining = rest.iter().map(|word| &line[word.clone()]);
        family_matches && path.all(|known| remaining.next().is_some_and(|typed| known.eq_ignore_ascii_case(typed)))
    })
}

fn one_typo(typed: &str, known: &str) -> bool {
    let typed_len = typed.chars().count();
    let known_len = known.chars().count();
    if typed_len.abs_diff(known_len) > 1 {
        return false;
    }
    let prefix = typed
        .chars()
        .zip(known.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let typed = typed.chars().skip(prefix + usize::from(typed_len >= known_len));
    let known = known.chars().skip(prefix + usize::from(known_len >= typed_len));
    typed.eq(known)
}

fn command_words(commands: &[CommandSpec], typed: &str) -> Option<usize> {
    if typed.is_empty() {
        return None;
    }
    let typed = typed.to_ascii_lowercase();
    commands
        .iter()
        .filter_map(|command| {
            let mut path = command.name.split_whitespace();
            if path.next()?.starts_with(&typed) {
                return Some(1 + path.count());
            }
            path.last().filter(|action| action.starts_with(&typed)).map(|_| 1)
        })
        .max()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Exact,
    Prefix,
    Action,
    ActionPrefix,
    Summary { at: usize },
    Ordered,
}

impl Rank {
    fn completes_on_enter(self) -> bool {
        matches!(self, Self::Exact | Self::Prefix | Self::Action | Self::ActionPrefix)
    }
}

fn rank(command: &CommandSpec, query: &str) -> Option<Rank> {
    if command.name == query {
        return Some(Rank::Exact);
    }
    if command.name.starts_with(query) {
        return Some(Rank::Prefix);
    }
    let action = command.name.rsplit(' ').next()?;
    if action == query {
        return Some(Rank::Action);
    }
    if action.starts_with(query) {
        return Some(Rank::ActionPrefix);
    }
    if query.len() <= 1 {
        return None;
    }
    if let Some(at) = command.summary.to_ascii_lowercase().find(query) {
        return Some(Rank::Summary { at });
    }
    let mut path = command.name.chars();
    query
        .chars()
        .all(|letter| path.any(|candidate| candidate == letter))
        .then_some(Rank::Ordered)
}

#[cfg(test)]
mod tests {
    use super::search;
    use crate::console::CommandSpec;

    const COMMANDS: &[CommandSpec] = &[
        CommandSpec {
            name: "account unban",
            arguments: "<account>",
            summary: "Lift a ban.",
            example: "account unban Nora",
        },
        CommandSpec {
            name: "account create",
            arguments: "<account>",
            summary: "Create an account.",
            example: "account create Nora",
        },
        CommandSpec {
            name: "account ban",
            arguments: "<account> [days]",
            summary: "Omit days to ban until lifted.",
            example: "account ban Nora 7",
        },
        CommandSpec {
            name: "status",
            arguments: "",
            summary: "Show the world and its players.",
            example: "status",
        },
        CommandSpec {
            name: "shutdown",
            arguments: "[seconds]",
            summary: "Stop immediately if seconds are omitted.",
            example: "shutdown 30",
        },
        CommandSpec {
            name: "quit",
            arguments: "",
            summary: "Stop at once.",
            example: "quit",
        },
    ];

    fn choices(line: &str) -> Vec<&'static str> {
        search(COMMANDS, line, line.len())
            .choices
            .iter()
            .map(|command| command.name)
            .collect()
    }

    #[test]
    fn an_earlier_summary_match_wins_over_catalog_order() {
        const COMMANDS: &[CommandSpec] = &[
            CommandSpec {
                name: "account ban",
                arguments: "<account> [days]",
                summary: "Ban an account. Omit days to ban until lifted.",
                example: "account ban Nora 7",
            },
            CommandSpec {
                name: "account unban",
                arguments: "<account>",
                summary: "Lift an account ban.",
                example: "account unban Nora",
            },
        ];
        let result = search(COMMANDS, "lift", 4);
        let names: Vec<_> = result.choices.iter().map(|command| command.name).collect();
        assert_eq!(names, ["account unban", "account ban"]);
    }

    #[test]
    fn a_bare_action_beats_a_summary_match() {
        assert_eq!(choices("BAN"), ["account ban", "account unban"]);
    }

    #[test]
    fn an_empty_line_offers_the_catalog_in_order() {
        assert_eq!(
            choices(""),
            [
                "account unban",
                "account create",
                "account ban",
                "status",
                "shutdown",
                "quit"
            ]
        );
    }

    #[test]
    fn a_family_lists_its_actions() {
        assert_eq!(choices("account "), ["account unban", "account create", "account ban"]);
    }

    #[test]
    fn a_short_prefix_offers_the_world_commands() {
        assert_eq!(choices("s"), ["status", "shutdown"]);
    }

    #[test]
    fn ordered_letters_and_summary_text_are_searchable() {
        assert_eq!(choices("stus"), ["status"]);
        assert_eq!(choices("players"), ["status"]);
        assert_eq!(choices("at once"), ["quit"]);
    }

    #[test]
    fn a_middle_edit_preserves_arguments_and_their_capitalization() {
        let mut line = "  account b  Nóra 7".to_owned();
        let result = search(COMMANDS, &line, "  account b".len());
        line.replace_range(result.replace, result.choices[0].name);
        assert_eq!(line, "  account ban  Nóra 7");
    }

    #[test]
    fn a_middle_edit_replaces_the_rest_of_the_command_word() {
        let mut line = "account bx Nóra 7".to_owned();
        let result = search(COMMANDS, &line, "account b".len());
        line.replace_range(result.replace, result.choices[0].name);
        assert_eq!(line, "account ban Nóra 7");
    }

    #[test]
    fn correcting_the_first_word_keeps_one_copy_of_the_action() {
        for (typed, cursor) in [("acount ban Nóra", 6), ("acxount ban Nóra", 0)] {
            let result = search(COMMANDS, typed, cursor);
            let command = result
                .choices
                .iter()
                .find(|choice| choice.name == "account ban")
                .unwrap();
            let mut line = typed.to_owned();
            line.replace_range(result.replace, command.name);
            assert_eq!(line, "account ban Nóra");
        }
    }

    #[test]
    fn completing_a_bare_action_preserves_its_argument() {
        let typed = "ban Nóra";
        let result = search(COMMANDS, typed, typed.len());
        let mut line = typed.to_owned();
        line.replace_range(result.replace, result.choices[0].name);
        assert_eq!(line, "account ban Nóra");
    }

    #[test]
    fn completing_an_action_before_its_arguments_preserves_every_separator() {
        for (query, rest) in [("bn", " Nora 7"), ("bn", "   Nóra  7"), ("b", "   Nóra  7")] {
            let typed = format!("{query}{rest}");
            let start_of_argument = typed.find('N').unwrap();
            for cursor in query.len()..=start_of_argument {
                let result = search(COMMANDS, &typed, cursor);
                let command = result
                    .choices
                    .iter()
                    .find(|choice| choice.name == "account ban")
                    .unwrap();
                let mut line = typed.clone();
                line.replace_range(result.replace, command.name);
                assert_eq!(line, format!("account ban{rest}"), "{typed:?} at {cursor}");
            }
        }
    }

    #[test]
    fn completing_a_missing_action_keeps_the_existing_argument() {
        for rest in ["  Nora 7", "  B 7"] {
            let typed = format!("account{rest}");
            for cursor in 7..=9 {
                let result = search(COMMANDS, &typed, cursor);
                let command = result
                    .choices
                    .iter()
                    .find(|choice| choice.name == "account ban")
                    .unwrap();
                let mut line = typed.clone();
                line.replace_range(result.replace, command.name);
                assert_eq!(line, format!("account ban{rest}"), "{typed:?} at {cursor}");
            }
        }
    }

    #[test]
    fn completing_before_an_existing_action_replaces_it() {
        let mut line = "account  ban Nóra 7".to_owned();
        let result = search(COMMANDS, &line, 8);
        let command = result
            .choices
            .iter()
            .find(|choice| choice.name == "account ban")
            .unwrap();
        line.replace_range(result.replace, command.name);
        assert_eq!(line, "account ban Nóra 7");
    }

    #[test]
    fn a_cursor_in_multibyte_text_leaves_it_intact() {
        let line = "account ban Nóra 7";
        let result = search(COMMANDS, line, "account ban N".len() + 1);
        assert_eq!(&line[result.replace], "account ban");
    }

    #[test]
    fn only_required_arguments_are_reported_missing() {
        for (line, missing) in [
            ("shutdown", false),
            ("ACCOUNT  BAN ", true),
            ("account ban Nóra ", false),
        ] {
            let result = search(COMMANDS, line, line.len());
            assert!(result.exact.is_some());
            assert_eq!(result.missing, missing, "{line}");
        }
    }

    #[test]
    fn examples_are_excluded_from_search_and_replacement() {
        let result = search(COMMANDS, "ban", 3);
        assert_eq!(result.choices[0].name, "account ban");
        assert_eq!(result.replace, 0..3);
        assert!(result.exact.is_none());
        assert!(choices("Nora").is_empty());
    }
}
