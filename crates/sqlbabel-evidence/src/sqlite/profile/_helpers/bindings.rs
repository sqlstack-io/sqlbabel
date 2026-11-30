//! A SQLite case's parameter bindings: each marker one SQLite names a parameter by, each value one literal, read with SQLite's own tokenizer.

use std::collections::BTreeSet;

use sqlbabel_syntax_sqlite::scan;
use sqlbabel_syntax_sqlite::scan::models::{Token, TokenKind};

use crate::cases::models::{CaseBinding, CaseDefinition};

/// The largest parameter number SQLite accepts by default, `SQLITE_MAX_VARIABLE_NUMBER`.
const MAX_PARAMETER_NUMBER: u32 = 32_766;

/// Why `case`'s bindings cannot be recorded: only a query case binds, each marker once, each value one literal.
pub(crate) fn binding_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    if case.bindings.is_empty() {
        return Vec::new();
    }
    if case.query.is_none() || case.effect.is_some() || case.canonical.is_some() {
        return vec![format!(
            "{label}: only a query case without a canonical spelling binds parameters"
        )];
    }
    let mut problems: Vec<String> = Vec::new();
    let mut markers: BTreeSet<&str> = BTreeSet::new();
    for binding in &case.bindings {
        if !markers.insert(&binding.marker) {
            problems.push(format!("{label}: `{}` is bound twice", binding.marker));
        }
        problems.extend(binding_problem(binding).map(|reason| format!("{label}: {reason}")));
    }
    problems
}

/// Why one binding cannot be recorded, if it cannot.
fn binding_problem(binding: &CaseBinding) -> Option<String> {
    if !marker_named(&binding.marker) {
        return Some(format!(
            "`{}` is no `?N`, `:name`, `@name` or `$name` marker",
            binding.marker
        ));
    }
    match literal(&scan(&binding.value)) {
        true => None,
        false => Some(format!(
            "the value of `{}`, `{}`, is no single literal",
            binding.marker, binding.value
        )),
    }
}

/// Whether `marker` is `?` and a parameter number SQLite accepts, without leading zeros, or `:`, `@` or `$` and a name of letters, digits and underscores.
fn marker_named(marker: &str) -> bool {
    let mut characters = marker.chars();
    match characters.next() {
        Some('?') => {
            let number = characters.as_str();
            !number.starts_with('0')
                && number
                    .parse::<u32>()
                    .is_ok_and(|number| (1..=MAX_PARAMETER_NUMBER).contains(&number))
                && number.chars().all(|character| character.is_ascii_digit())
        }
        Some(':' | '@' | '$') => {
            let name = characters.as_str();
            !name.is_empty()
                && name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
        }
        _ => false,
    }
}

/// Whether `tokens` are one string, blob or number, a number optionally signed, or `NULL`.
fn literal(tokens: &[Token]) -> bool {
    let unsigned = match tokens {
        [sign, rest @ ..] if matches!(sign.kind, TokenKind::Op("MINUS" | "PLUS")) => {
            return matches!(rest, [number] if matches!(number.kind, TokenKind::Number(_)));
        }
        unsigned => unsigned,
    };
    matches!(
        unsigned,
        [token] if matches!(
            token.kind,
            TokenKind::String | TokenKind::Blob | TokenKind::Number(_) | TokenKind::Keyword("NULL")
        )
    )
}
