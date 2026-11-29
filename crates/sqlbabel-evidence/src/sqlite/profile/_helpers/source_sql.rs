//! The source SQL of a case recorded on SQLite: the input rows as one `VALUES` list of literals, which keep their own storage classes.

use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN, VALUE_COLUMN};

/// `WITH input(ordinal, ...) AS (VALUES (1, v, ...), ...) <query>`.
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
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.columns.iter().map(|column| column.name.as_str()));
    let rows: Vec<String> = case
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut cells: Vec<String> = vec![(index + 1).to_string()];
            cells.extend(row.iter().cloned());
            format!("({})", cells.join(", "))
        })
        .collect();
    format!(
        "WITH {INPUT_RELATION}({}) AS (VALUES {}) {body}",
        names.join(", "),
        rows.join(", ")
    )
}
