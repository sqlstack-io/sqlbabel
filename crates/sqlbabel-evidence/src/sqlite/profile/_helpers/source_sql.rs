//! The source SQL of a case recorded on SQLite: the input rows as one `VALUES` list of literals, which keep their own storage classes.

use crate::cases::_helpers::source_sql::case_query;
use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN};

/// `WITH input(ordinal, ...) AS (VALUES (1, v, ...), ...) <query>`.
pub(crate) fn values_source_sql(case: &CaseDefinition, spelling: Spelling) -> String {
    let body: String = case_query(case, spelling);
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
