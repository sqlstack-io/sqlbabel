//! The source SQL of a case recorded on PostgreSQL: the input rows as one parenthesised `VALUES` list.

use crate::cases::_helpers::source_sql::case_query;
use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN};

/// `WITH input AS (SELECT * FROM (VALUES (1, CAST(v AS T)), ...) AS input(ordinal, ...)) <query>`.
pub(crate) fn values_source_sql(case: &CaseDefinition, spelling: Spelling) -> String {
    let body: String = case_query(case, spelling);
    if case.rows.is_empty() {
        return body;
    }
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.columns.iter().map(|column| column.name.as_str()));
    let mut rows: Vec<String> = Vec::with_capacity(case.rows.len());
    for (index, row) in case.rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![(index + 1).to_string()];
        for (value, column) in row.iter().zip(&case.columns) {
            cells.push(format!("CAST({value} AS {})", column.data_type));
        }
        rows.push(format!("({})", cells.join(", ")));
    }
    format!(
        "WITH {INPUT_RELATION} AS (SELECT * FROM (VALUES {}) AS {INPUT_RELATION}({})) {body}",
        rows.join(", "),
        names.join(", ")
    )
}
