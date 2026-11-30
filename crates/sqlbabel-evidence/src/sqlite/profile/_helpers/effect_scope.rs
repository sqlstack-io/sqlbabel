//! The scope of a SQLite effect case: each statement one the allow-list starts with, holding no word that reaches a file, another database or SQLite's own tables, read with SQLite's own tokenizer.

use sqlbabel_syntax_sqlite::scan;
use sqlbabel_syntax_sqlite::scan::models::{Token, TokenKind};

use crate::cases::models::CaseDefinition;
use crate::sqlite::profile::constants::{
    CREATE_KEYWORD, CREATE_PREFIX_WORDS, EFFECT_PRAGMA, EFFECT_STATEMENTS, OUTSIDE_WORDS,
    PRAGMA_KEYWORD, SQLITE_NAME_START, VIRTUAL_WORD,
};

/// Why `case`'s setup or statements could reach outside the in-memory database it runs in.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    case.setup
        .iter()
        .chain(&effect.statements)
        .filter_map(|statement| labelled_problem(label, statement))
        .collect()
}

/// Why `statement` is outside the allow-list, labelled with the case and the statement.
fn labelled_problem(label: &str, statement: &str) -> Option<String> {
    let reason = statement_problem(&scan(statement))?;
    Some(format!("{label}: `{statement}` {reason}"))
}

/// Why one statement's tokens are outside the allow-list, if they are.
fn statement_problem(tokens: &[Token]) -> Option<String> {
    let first = match tokens.first().map(|token| token.kind) {
        Some(TokenKind::Keyword(keyword)) => keyword,
        _ => return Some("starts with no statement keyword".to_owned()),
    };
    if !EFFECT_STATEMENTS.contains(&first) {
        return Some(format!(
            "is a {first} statement, which an effect case may not run"
        ));
    }
    let virtual_table = tokens
        .iter()
        .skip(1)
        .take(CREATE_PREFIX_WORDS)
        .any(|token| token.kind == TokenKind::Keyword(VIRTUAL_WORD));
    if first == CREATE_KEYWORD && virtual_table {
        return Some("creates a virtual table, which an effect case may not run".to_owned());
    }
    if let Some(token) = tokens.iter().find(|token| reaches_outside(token)) {
        return Some(format!(
            "names `{}`, which reaches outside the case",
            token.value
        ));
    }
    let pragma = tokens
        .get(1)
        .is_some_and(|token| token.value.eq_ignore_ascii_case(EFFECT_PRAGMA));
    match first == PRAGMA_KEYWORD && !pragma {
        true => Some(format!("is a pragma other than {EFFECT_PRAGMA}")),
        false => None,
    }
}

/// Whether a token ends the statement, cannot be read, or names a word or table outside the case.
fn reaches_outside(token: &Token) -> bool {
    let word = token.value.to_ascii_lowercase();
    match token.kind {
        TokenKind::Op("SEMI") | TokenKind::Fault => true,
        TokenKind::Keyword(_) | TokenKind::Ident | TokenKind::Quoted(_) => {
            OUTSIDE_WORDS.contains(&word.as_str()) || word.starts_with(SQLITE_NAME_START)
        }
        _ => false,
    }
}
