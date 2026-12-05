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
/// The words a statement's verb can be.
const VERBS: &[&str] = &["CREATE", "INSERT", "REPLACE", "UPDATE", "DELETE", "SELECT"];
/// The table options a `CREATE TABLE` may end with.
const TABLE_OPTIONS: &[&str] = &["WITHOUT", "STRICT"];
const RETURNING: &str = "RETURNING";
const TABLE: &str = "TABLE";
const OR: &str = "OR";
const SET: &str = "SET";
const FROM: &str = "FROM";
const INTO: &str = "INTO";
const AS: &str = "AS";
const STRICT: &str = "STRICT";
const REFERENCES: &str = "REFERENCES";
const NOT_NULL: [&str; 2] = ["NOT", "NULL"];
const AUTOINCREMENT: &str = "AUTOINCREMENT";

/// The form keys of an effect case's statements, separated by `;`.
pub(crate) fn sqlite_effect_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| token.kind != TokenKind::Fault)
        .collect();
    tokens
        .split(|token| token.kind == TokenKind::Op("SEMI"))
        .flat_map(statement_keys)
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The token's word in upper case, for a keyword or an unquoted name.
fn word(token: &Token) -> Option<String> {
    matches!(token.kind, TokenKind::Keyword(_) | TokenKind::Ident)
        .then(|| token.value.to_ascii_uppercase())
}

/// Whether `token` is the word `expected`.
fn is_word(token: &Token, expected: &str) -> bool {
    word(token).is_some_and(|word| word == expected)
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

/// The position in `words` of the word `expected`, if any.
fn find_word(words: &[(usize, String)], expected: &str) -> Option<usize> {
    words.iter().position(|(_, word)| word == expected)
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
fn statement_keys(tokens: &[Token]) -> BTreeSet<&'static str> {
    let words = top_words(tokens);
    let Some(verb) = words
        .iter()
        .position(|(_, word)| VERBS.contains(&word.as_str()))
    else {
        return BTreeSet::new();
    };
    let rest = &words[verb..];
    let mut keys: BTreeSet<&'static str> = match rest[0].1.as_str() {
        "CREATE" => {
            let kind = rest[1..]
                .iter()
                .find(|(_, word)| !matches!(word.as_str(), "TEMP" | "TEMPORARY"));
            match kind.is_some_and(|(_, word)| word == TABLE) {
                true => create_table_keys(tokens, rest),
                false => BTreeSet::new(),
            }
        }
        "INSERT" | "REPLACE" => insert_keys(tokens, rest),
        "UPDATE" => update_keys(tokens, rest),
        "DELETE" => delete_keys(tokens, rest),
        _ => BTreeSet::new(),
    };
    if RETURNING_VERBS.contains(&rest[0].1.as_str()) && find_word(rest, RETURNING).is_some() {
        keys.insert("returning");
    }
    keys
}

/// The keys of an `UPDATE`: a qualified table name, and a column name list after `SET`.
fn update_keys(tokens: &[Token], words: &[(usize, String)]) -> BTreeSet<&'static str> {
    let start = match words.get(1) {
        Some((_, word)) if word == OR => 3,
        _ => 1,
    };
    let set = find_word(words, SET);
    let end = set.map_or(tokens.len(), |set| words[set].0);
    let mut keys: BTreeSet<&'static str> =
        qualified_keys(&tokens[words.get(start).map_or(end, |(at, _)| *at)..end]);
    if set.is_some_and(|set| {
        tokens
            .get(words[set].0 + 1)
            .is_some_and(|token| token.kind == TokenKind::Op("LP"))
    }) {
        keys.insert("column_name_list");
    }
    keys
}

/// The keys of a `DELETE`: a qualified table name.
fn delete_keys(tokens: &[Token], words: &[(usize, String)]) -> BTreeSet<&'static str> {
    let Some(from) = find_word(words, FROM) else {
        return BTreeSet::new();
    };
    let end = words[from + 1..]
        .iter()
        .find(|(_, word)| DELETE_TARGET_ENDS.contains(&word.as_str()))
        .map_or(tokens.len(), |(at, _)| *at);
    qualified_keys(&tokens[words[from].0 + 1..end])
}

/// `qualified_table_name` when the table name of an `UPDATE` or `DELETE` has a schema, an alias or an index hint.
fn qualified_keys(target: &[Token]) -> BTreeSet<&'static str> {
    let qualified = target.iter().any(|token| {
        token.kind == TokenKind::Op("DOT")
            || word(token).is_some_and(|word| QUALIFIERS.contains(&word.as_str()))
    });
    qualified
        .then_some("qualified_table_name")
        .into_iter()
        .collect()
}

/// The key of the word that starts an `INSERT`'s rows, if `word` is one.
fn insert_source(word: &str) -> Option<&'static str> {
    INSERT_SOURCES
        .iter()
        .find(|(source, _)| *source == word)
        .map(|(_, key)| *key)
}

/// The keys of an `INSERT`: where its rows come from, and whether it lists its columns.
fn insert_keys(tokens: &[Token], words: &[(usize, String)]) -> BTreeSet<&'static str> {
    let Some(into) = find_word(words, INTO).map(|into| words[into].0) else {
        return BTreeSet::new();
    };
    let source = words
        .iter()
        .filter(|(at, _)| *at > into)
        .find_map(|(at, word)| Some((*at, insert_source(word)?)));
    let end = source.map_or(tokens.len(), |(at, _)| at);
    let listed = tokens[into..end]
        .iter()
        .any(|token| token.kind == TokenKind::Op("LP"));
    listed
        .then_some("column_name_list")
        .into_iter()
        .chain(source.map(|(_, key)| key))
        .collect()
}

/// The keys of a `CREATE TABLE`: `AS` a query, or its columns, constraints and table options.
fn create_table_keys(tokens: &[Token], words: &[(usize, String)]) -> BTreeSet<&'static str> {
    let open = tokens
        .iter()
        .position(|token| token.kind == TokenKind::Op("LP"));
    let query = find_word(words, AS).is_some_and(|at| open.is_none_or(|open| words[at].0 < open));
    let Some(open) = open.filter(|_| !query) else {
        return BTreeSet::from(["create_table_as"]);
    };
    let close = closing(tokens, open);
    let mut keys: BTreeSet<&'static str> = BTreeSet::from(["create_table_columns"]);
    let mut start = open + 1;
    let mut depth: usize = 0;
    for position in open + 1..=close.min(tokens.len().saturating_sub(1)) {
        match tokens[position].kind {
            TokenKind::Op("LP") => depth += 1,
            TokenKind::Op("RP") if depth > 0 => depth -= 1,
            TokenKind::Op("COMMA" | "RP") if depth == 0 => {
                keys.extend(element_keys(&tokens[start..position]));
                start = position + 1;
            }
            _ => {}
        }
    }
    keys.extend(table_option_keys(&tokens[(close + 1).min(tokens.len())..]));
    keys
}

/// The keys of the table options after a `CREATE TABLE`'s list.
fn table_option_keys(options: &[Token]) -> BTreeSet<&'static str> {
    let words: Vec<(usize, String)> = top_words(options);
    let any_option = words
        .iter()
        .any(|(_, word)| TABLE_OPTIONS.contains(&word.as_str()));
    let strict = find_word(&words, STRICT).is_some();
    any_option
        .then_some("table_options")
        .into_iter()
        .chain(strict.then_some("table_strict"))
        .collect()
}

/// The keys of one element of a `CREATE TABLE`'s list: a table constraint, or a column with its constraints.
fn element_keys(element: &[Token]) -> BTreeSet<&'static str> {
    let words: Vec<String> = top_words(element)
        .into_iter()
        .map(|(_, word)| word)
        .collect();
    let named = match words.first().map(String::as_str) {
        Some("CONSTRAINT") => words.get(2..).unwrap_or_default(),
        _ => &words[..],
    };
    let mut keys: BTreeSet<&'static str> = BTreeSet::new();
    if words.iter().any(|word| word == REFERENCES) {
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
        Some("PRIMARY") if element.iter().any(|token| is_word(token, AUTOINCREMENT)) => {
            keys.insert("table_primary_key_autoincrement");
        }
        Some("PRIMARY" | "UNIQUE") => {
            keys.insert("table_primary_key_or_unique");
        }
        Some(_) => {
            keys.insert("column_def");
            keys.extend(column_constraint_keys(&words[1..]));
        }
        None => {}
    }
    keys
}

/// The keys of the constraints among a column definition's words after its name.
fn column_constraint_keys(words: &[String]) -> BTreeSet<&'static str> {
    let not_null = words.windows(2).any(|pair| pair == NOT_NULL);
    not_null
        .then_some("column_not_null")
        .into_iter()
        .chain(words.iter().filter_map(|word| column_constraint(word)))
        .collect()
}

/// The key of the column constraint `word` opens, if it opens one.
fn column_constraint(word: &str) -> Option<&'static str> {
    COLUMN_CONSTRAINTS
        .iter()
        .find(|(opening, _)| *opening == word)
        .map(|(_, key)| *key)
}
