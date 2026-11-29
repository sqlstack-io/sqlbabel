//! SQLite: the spelling keys of a statement's tokens, read with its own scanner, telling apart forms the shared tree reads as one.

use std::collections::BTreeSet;

use sqlbabel_parse::sqlite::scan::main::scan::scan;
use sqlbabel_parse::sqlite::scan::models::{NumberKind, Quote, Token, TokenKind};

use crate::statements::constants::SPELLING;

/// The operators SQLite writes two ways, as written, and their spelling keys.
const OPERATORS: &[(&str, &str)] = &[("==", "op_eq_eq"), ("!=", "op_bang_eq")];

/// The keywords whose spelling names a form of its own: the null tests and the literal keywords.
const KEYWORDS: &[(&str, &str)] = &[
    ("ISNULL", "isnull"),
    ("NOTNULL", "notnull"),
    ("TRUE", "true"),
    ("FALSE", "false"),
    ("CURRENT_DATE", "current_date"),
    ("CURRENT_TIME", "current_time"),
    ("CURRENT_TIMESTAMP", "current_timestamp"),
];

/// The keys of the comments in the text between two tokens.
fn comments(gap: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    if gap.contains("--") {
        keys.push("line_comment");
    }
    if gap.contains("/*") {
        keys.push("block_comment");
    }
    keys
}

/// The key of a token whose spelling names a form.
fn token_key(token: &Token, text: &str) -> Option<&'static str> {
    match token.kind {
        TokenKind::Quoted(Quote::Double) => Some("quoted_double"),
        TokenKind::Quoted(Quote::Backtick) => Some("quoted_backtick"),
        TokenKind::Quoted(Quote::Bracket) => Some("quoted_bracket"),
        TokenKind::String => Some("string"),
        TokenKind::Blob => Some("blob"),
        TokenKind::Number(NumberKind::Separated | NumberKind::Misseparated) => {
            Some("digit_separator")
        }
        TokenKind::Number(NumberKind::Integer)
            if text.len() > 1 && text[1..].starts_with(['x', 'X']) =>
        {
            Some("hex_integer")
        }
        TokenKind::Number(NumberKind::Integer) => Some("integer"),
        TokenKind::Number(NumberKind::Float) if text.starts_with('.') || text.ends_with('.') => {
            Some("fraction")
        }
        TokenKind::Number(NumberKind::Float) if text.contains(['e', 'E']) => Some("exponent"),
        TokenKind::Number(NumberKind::Float) => Some("decimal"),
        TokenKind::Op(_) => OPERATORS
            .iter()
            .find(|(written, _)| *written == text)
            .map(|(_, key)| *key),
        TokenKind::Keyword(_) => KEYWORDS
            .iter()
            .find(|(written, _)| written.eq_ignore_ascii_case(text))
            .map(|(_, key)| *key),
        _ => None,
    }
}

/// Whether the token is the keyword `word`.
fn is_word(token: Option<&Token>, word: &str) -> bool {
    token.is_some_and(|token| {
        matches!(token.kind, TokenKind::Keyword(_)) && token.value.eq_ignore_ascii_case(word)
    })
}

/// The spelling keys of SQLite `sql`: how its names, literals, numbers and comments are written, the operators it writes two ways, and the postfix `NOT NULL` test.
pub(crate) fn sqlite_token_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| token.kind != TokenKind::Fault)
        .collect();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    let mut previous_end = 0;
    for (position, token) in tokens.iter().enumerate() {
        keys.extend(comments(
            sql.get(previous_end..token.start).unwrap_or_default(),
        ));
        previous_end = token.end;
        let text = sql.get(token.start..token.end).unwrap_or_default();
        if let Some(key) = token_key(token, text) {
            keys.insert(key);
        }
        let before = position.checked_sub(1).and_then(|index| tokens.get(index));
        if is_word(Some(token), "NOT")
            && is_word(tokens.get(position + 1), "NULL")
            && !is_word(before, "IS")
        {
            keys.insert("not_null");
        }
    }
    keys.extend(comments(sql.get(previous_end..).unwrap_or_default()));
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}
