//! SQLite: the keys of an effect case's statements that tell apart documented forms the shared tree reads as one statement node: the parts of `CREATE TABLE`, the `INSERT` forms, `RETURNING` and a qualified table name.

use std::collections::BTreeSet;

use sqlbabel_parse::sqlite::scan::main::scan::scan;
use sqlbabel_parse::sqlite::scan::models::{Token, TokenKind};

use crate::statements::constants::SPELLING;

/// The words that open a column constraint, and their keys; `NOT NULL` is matched as a pair.
const COLUMN_CONSTRAINTS: &[(&str, &str)] = &[
    ("CHECK", "column_check"),
    ("COLLATE", "column_collate"),
    ("DEFAULT", "column_default"),
    ("REFERENCES", "column_references"),
    ("GENERATED", "column_generated"),
    ("AS", "column_generated"),
    ("PRIMARY", "column_primary_key"),
    ("UNIQUE", "column_unique"),
];
/// The words that start an `INSERT`'s rows, and their keys.
const INSERT_SOURCES: &[(&str, &str)] = &[
    ("VALUES", "insert_values"),
    ("SELECT", "insert_select"),
    ("WITH", "insert_select"),
    ("DEFAULT", "insert_default_values"),
];
/// The words a `DELETE`'s table name ends before.
const DELETE_TARGET_ENDS: &[&str] = &["WHERE", "RETURNING", "ORDER", "LIMIT"];
/// The words that make a table name qualified beyond its name: an alias and the index hints (`.` is the schema's).
const QUALIFIERS: &[&str] = &["AS", "INDEXED", "NOT"];
/// The statement words that can carry a `RETURNING` clause.
const RETURNING_VERBS: &[&str] = &["INSERT", "REPLACE", "UPDATE", "DELETE"];

/// The form keys of an effect case's statements, separated by `;`.
pub(crate) fn sqlite_effect_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| token.kind != TokenKind::Fault)
        .collect();
    let mut keys: BTreeSet<&'static str> = BTreeSet::new();
    for statement in tokens.split(|token| token.kind == TokenKind::Op("SEMI")) {
        statement_keys(statement, &mut keys);
    }
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The token's word in upper case, for a keyword or an unquoted name.
fn word(token: &Token) -> Option<String> {
    matches!(token.kind, TokenKind::Keyword(_) | TokenKind::Ident)
        .then(|| token.value.to_ascii_uppercase())
}

/// The positions and words of `tokens` outside parentheses.
fn top_words(tokens: &[Token]) -> Vec<(usize, String)> {
    let mut depth: usize = 0;
    let mut words: Vec<(usize, String)> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Op("LP") => depth += 1,
            TokenKind::Op("RP") => depth = depth.saturating_sub(1),
            _ if depth == 0 => words.extend(word(token).map(|word| (position, word))),
            _ => {}
        }
    }
    words
}

/// The position of the `)` that closes the `(` at `open`.
fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth: usize = 0;
    for (position, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::Op("LP") => depth += 1,
            TokenKind::Op("RP") if depth == 1 => return position,
            TokenKind::Op("RP") => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    tokens.len()
}

/// The keys of one statement, by the verb that starts it after any `WITH` clause.
fn statement_keys(tokens: &[Token], keys: &mut BTreeSet<&'static str>) {
    let words = top_words(tokens);
    let verbs = ["CREATE", "INSERT", "REPLACE", "UPDATE", "DELETE", "SELECT"];
    let Some(verb) = words
        .iter()
        .position(|(_, word)| verbs.contains(&word.as_str()))
    else {
        return;
    };
    let rest = &words[verb..];
    if RETURNING_VERBS.contains(&rest[0].1.as_str())
        && rest.iter().any(|(_, word)| word == "RETURNING")
    {
        keys.insert("returning");
    }
    match rest[0].1.as_str() {
        "CREATE" => {
            let kind = rest[1..]
                .iter()
                .find(|(_, word)| !matches!(word.as_str(), "TEMP" | "TEMPORARY"));
            if kind.is_some_and(|(_, word)| word == "TABLE") {
                create_table_keys(tokens, rest, keys);
            }
        }
        "INSERT" | "REPLACE" => insert_keys(tokens, rest, keys),
        "UPDATE" => {
            let start = match rest.get(1) {
                Some((_, word)) if word == "OR" => 3,
                _ => 1,
            };
            let set = rest.iter().position(|(_, word)| word == "SET");
            let end = set.map_or(tokens.len(), |set| rest[set].0);
            qualified_keys(
                &tokens[rest.get(start).map_or(end, |(at, _)| *at)..end],
                keys,
            );
            if let Some(set) = set
                && tokens
                    .get(rest[set].0 + 1)
                    .is_some_and(|token| token.kind == TokenKind::Op("LP"))
            {
                keys.insert("column_name_list");
            }
        }
        "DELETE" => {
            let Some(from) = rest.iter().position(|(_, word)| word == "FROM") else {
                return;
            };
            let end = rest[from + 1..]
                .iter()
                .find(|(_, word)| DELETE_TARGET_ENDS.contains(&word.as_str()))
                .map_or(tokens.len(), |(at, _)| *at);
            qualified_keys(&tokens[rest[from].0 + 1..end], keys);
        }
        _ => {}
    }
}

/// `qualified_table_name` when the table name of an `UPDATE` or `DELETE` has a schema, an alias or an index hint.
fn qualified_keys(target: &[Token], keys: &mut BTreeSet<&'static str>) {
    let qualified = target.iter().any(|token| {
        token.kind == TokenKind::Op("DOT")
            || word(token).is_some_and(|word| QUALIFIERS.contains(&word.as_str()))
    });
    if qualified {
        keys.insert("qualified_table_name");
    }
}

/// The keys of an `INSERT`: where its rows come from, and whether it lists its columns.
fn insert_keys(tokens: &[Token], words: &[(usize, String)], keys: &mut BTreeSet<&'static str>) {
    let Some(into) = words.iter().find(|(_, word)| word == "INTO") else {
        return;
    };
    let source = words
        .iter()
        .filter(|(at, _)| *at > into.0)
        .find_map(|(at, word)| {
            INSERT_SOURCES
                .iter()
                .find(|(source, _)| source == word)
                .map(|(_, key)| (*at, *key))
        });
    let end = source.map_or(tokens.len(), |(at, _)| at);
    if tokens[into.0..end]
        .iter()
        .any(|token| token.kind == TokenKind::Op("LP"))
    {
        keys.insert("column_name_list");
    }
    keys.extend(source.map(|(_, key)| key));
}

/// The keys of a `CREATE TABLE`: `AS` a query, or its columns, constraints and table options.
fn create_table_keys(
    tokens: &[Token],
    words: &[(usize, String)],
    keys: &mut BTreeSet<&'static str>,
) {
    let open = tokens
        .iter()
        .position(|token| token.kind == TokenKind::Op("LP"));
    let query = words
        .iter()
        .find(|(_, word)| word == "AS")
        .is_some_and(|(at, _)| open.is_none_or(|open| *at < open));
    let Some(open) = open.filter(|_| !query) else {
        keys.insert("create_table_as");
        return;
    };
    keys.insert("create_table_columns");
    let close = closing(tokens, open);
    let mut start = open + 1;
    let mut depth: usize = 0;
    for position in open + 1..=close.min(tokens.len().saturating_sub(1)) {
        match tokens[position].kind {
            TokenKind::Op("LP") => depth += 1,
            TokenKind::Op("RP") if depth > 0 => depth -= 1,
            TokenKind::Op("COMMA" | "RP") if depth == 0 => {
                element_keys(&tokens[start..position], keys);
                start = position + 1;
            }
            _ => {}
        }
    }
    let options: Vec<String> = top_words(&tokens[(close + 1).min(tokens.len())..])
        .into_iter()
        .map(|(_, word)| word)
        .collect();
    if options
        .iter()
        .any(|word| word == "WITHOUT" || word == "STRICT")
    {
        keys.insert("table_options");
    }
    if options.iter().any(|word| word == "STRICT") {
        keys.insert("table_strict");
    }
}

/// The keys of one element of a `CREATE TABLE`'s list: a table constraint, or a column with its constraints.
fn element_keys(element: &[Token], keys: &mut BTreeSet<&'static str>) {
    let words: Vec<String> = top_words(element)
        .into_iter()
        .map(|(_, word)| word)
        .collect();
    let named = match words.first().map(String::as_str) {
        Some("CONSTRAINT") => words.get(2..).unwrap_or_default(),
        _ => &words[..],
    };
    if words.iter().any(|word| word == "REFERENCES") {
        keys.insert("foreign_key_clause");
    }
    if words.windows(2).any(|pair| pair == ["ON", "CONFLICT"]) {
        keys.insert("conflict_clause");
    }
    match named.first().map(String::as_str) {
        Some("CHECK") => {
            keys.insert("table_check");
        }
        Some("FOREIGN") => {
            keys.insert("table_foreign_key");
        }
        Some("PRIMARY" | "UNIQUE") => {
            let autoincrement = element
                .iter()
                .any(|token| word(token).is_some_and(|word| word == "AUTOINCREMENT"));
            keys.insert(match (named[0].as_str(), autoincrement) {
                ("PRIMARY", true) => "table_primary_key_autoincrement",
                _ => "table_primary_key_or_unique",
            });
        }
        Some(_) => {
            keys.insert("column_def");
            for (position, word) in words.iter().enumerate().skip(1) {
                if word == "NOT" && words.get(position + 1).is_some_and(|next| next == "NULL") {
                    keys.insert("column_not_null");
                }
                keys.extend(
                    COLUMN_CONSTRAINTS
                        .iter()
                        .find(|(opening, _)| opening == word)
                        .map(|(_, key)| *key),
                );
            }
        }
        None => {}
    }
}
