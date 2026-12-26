use regex::Regex;

use crate::patterns::main::are_match_pattern::are_match_pattern;
use crate::patterns::main::similar_to_are::similar_to_are;
use crate::patterns::models::Unread;

/// PostgreSQL 17's answers, recorded from a C-locale database: a first line of texts as JSON, then for each operator and pattern either one character per text, `1` where the text matches and `0` where it does not, or `!` and the SQLSTATE PostgreSQL refuses the pattern with.
const PG17_MATCHES: &str = include_str!("pg17_matches.tsv");
/// The outcome of a pattern PostgreSQL or the reader refuses.
const REFUSED: &str = "!refused";
/// The outcome of a pattern the reader does not read.
const UNSUPPORTED: &str = "unsupported";

/// How the reader's patterns for `operator` compare with PostgreSQL 17's recorded answers: each difference, then each pattern PostgreSQL reads that the reader refuses, sorted.
pub(crate) fn compared_with_postgres(operator: &str) -> (Vec<String>, Vec<String>) {
    let mut lines = PG17_MATCHES.lines();
    let texts: Vec<String> = serde_json::from_str(
        lines
            .next()
            .and_then(|header| header.strip_prefix("texts\t"))
            .unwrap_or_default(),
    )
    .unwrap_or_else(|error| panic!("the fixture starts with its texts as JSON: {error}"));
    let records: Vec<(String, String, String)> = lines
        .map(|line| {
            line.splitn(3, '\t')
                .map(str::to_owned)
                .collect::<Vec<String>>()
        })
        .filter(|fields| fields.first().map(String::as_str) == Some(operator))
        .map(|fields| {
            let pattern: String = serde_json::from_str(&fields[1])
                .unwrap_or_else(|error| panic!("{} is not JSON text: {error}", fields[1]));
            let expected: String = fields[2]
                .starts_with('!')
                .then(|| REFUSED.to_owned())
                .unwrap_or_else(|| fields[2].clone());
            let found: String = outcome(operator, &pattern, &texts);
            (pattern, expected, found)
        })
        .collect();
    let differences: Vec<String> = records
        .iter()
        .filter(|(_, expected, found)| {
            found != expected && !(found == UNSUPPORTED && expected != REFUSED)
        })
        .map(|(pattern, expected, found)| {
            format!("{operator} {pattern:?}: PostgreSQL {expected}, read {found}")
        })
        .collect();
    let mut unsupported: Vec<String> = records
        .into_iter()
        .filter(|(_, expected, found)| found == UNSUPPORTED && expected != REFUSED)
        .map(|(pattern, _, _)| pattern)
        .collect();
    unsupported.sort();
    (differences, unsupported)
}

/// What the reader makes of `pattern` under `operator`: one character per text, `1` where its pattern matches the text, the regex crate's error where it cannot compile it, or how the reader refuses it.
fn outcome(operator: &str, pattern: &str, texts: &[String]) -> String {
    let read: Result<String, Unread> = [
        ("~", are_match_pattern(pattern, false)),
        ("~*", are_match_pattern(pattern, true)),
    ]
    .into_iter()
    .find(|(op, _)| *op == operator)
    .map(|(_, read)| read)
    .unwrap_or_else(|| {
        similar_to_are(pattern, None).and_then(|are| are_match_pattern(&are, false))
    });
    read.map_or_else(
        |unread| {
            matches!(unread, Unread::Unsupported(_))
                .then_some(UNSUPPORTED)
                .unwrap_or(REFUSED)
                .to_owned()
        },
        |written| {
            Regex::new(&written).map_or_else(
                |error| error.to_string(),
                |regex| {
                    texts
                        .iter()
                        .map(|text| char::from(b'0' + u8::from(regex.is_match(text))))
                        .collect()
                },
            )
        },
    )
}
