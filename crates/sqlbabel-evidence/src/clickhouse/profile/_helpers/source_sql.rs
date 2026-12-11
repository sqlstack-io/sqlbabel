//! The source SQL of a case recorded on ClickHouse: the input rows as one `values()` table function with the declared column types.

use crate::cases::models::{CaseDefinition, Spelling};
use crate::clickhouse::profile::constants::{
    ORDINAL_TYPE, RECURSIVE_KEYWORD, STRING_ESCAPED, WITH_KEYWORD,
};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN, VALUE_COLUMN};

/// `WITH input AS (SELECT * FROM values('ordinal UInt32, x T', (1, v), ...)) <query>`; a query with its own `WITH` gets the input as its first CTE.
pub(crate) fn values_source_sql(case: &CaseDefinition, spelling: Spelling) -> String {
    let written = match spelling {
        Spelling::Source => case.expression.as_ref().or(case.query.as_ref()),
        Spelling::Canonical => case.canonical.as_ref(),
    };
    let body: String = match (&case.expression, written) {
        (Some(_), Some(expression)) => format!(
            "SELECT {expression} AS {VALUE_COLUMN} FROM {INPUT_RELATION} ORDER BY {ORDINAL_COLUMN}"
        ),
        (None, Some(query)) => query.clone(),
        (_, None) => String::new(),
    };
    if case.rows.is_empty() {
        return body;
    }
    let mut structure: Vec<String> = vec![format!("{ORDINAL_COLUMN} {ORDINAL_TYPE}")];
    structure.extend(
        case.columns
            .iter()
            .map(|column| format!("{} {}", column.name, column.data_type)),
    );
    let mut rows: Vec<String> = Vec::with_capacity(case.rows.len());
    for (index, row) in case.rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![(index + 1).to_string()];
        cells.extend(row.iter().cloned());
        rows.push(format!("({})", cells.join(", ")));
    }
    let fixture = format!(
        "{INPUT_RELATION} AS (SELECT * FROM values({}, {}))",
        string_literal(&structure.join(", ")),
        rows.join(", ")
    );
    match own_with(&body) {
        Some((true, rest)) => format!("{WITH_KEYWORD} {RECURSIVE_KEYWORD} {fixture}, {rest}"),
        Some((false, rest)) => format!("{WITH_KEYWORD} {fixture}, {rest}"),
        None => format!("{WITH_KEYWORD} {fixture} {body}"),
    }
}

/// `text` as a ClickHouse string literal: quoted, a backslash and a quote escaped with a backslash.
fn string_literal(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('\'');
    for character in text.chars() {
        if STRING_ESCAPED.contains(&character) {
            literal.push('\\');
        }
        literal.push(character);
    }
    literal.push('\'');
    literal
}

/// Whether `query` opens with its own `WITH`, then `RECURSIVE`, and what follows them.
fn own_with(query: &str) -> Option<(bool, &str)> {
    let rest = keyword(query.trim_start(), WITH_KEYWORD)?;
    if let Some(after) = keyword(rest, RECURSIVE_KEYWORD) {
        return Some((true, after));
    }
    Some((false, rest))
}

/// What follows `word` at the start of `text`, in any case, and the space after it, which must be there.
fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text
        .get(..word.len())
        .filter(|start| start.eq_ignore_ascii_case(word))
        .map(|_| &text[word.len()..])?;
    let after = rest.trim_start();
    (after.len() < rest.len()).then_some(after)
}
