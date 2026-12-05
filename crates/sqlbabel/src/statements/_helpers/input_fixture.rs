//! A SQLite case's input fixture, `WITH input(ordinal, …) AS (VALUES (1, …), …) `, and the query after it.

use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{INPUT_RELATION, ORDINAL_COLUMN};

/// How many rows a SQLite fixture of the ordinal alone holds, `WITH input(ordinal) AS (VALUES (1), …) `, or 0 when the SQL starts with none.
fn ordinal_rows(source_sql: &str) -> usize {
    let prefix = format!("WITH {INPUT_RELATION}({ORDINAL_COLUMN}) AS (VALUES (1)");
    let Some(mut rest) = source_sql.strip_prefix(&prefix) else {
        return 0;
    };
    let mut rows = 1;
    while let Some(after) = rest.strip_prefix(&format!(", ({})", rows + 1)) {
        rest = after;
        rows += 1;
    }
    rows
}

/// Row `row` of a SQLite case's fixture as its `VALUES` list writes it: the ordinal, then each input's cell.
fn sqlite_row(case: &LoadedCase, row: usize) -> String {
    let mut cells: Vec<String> = vec![(row + 1).to_string()];
    for input in &case.inputs {
        cells.push(input.cells.get(row).cloned().unwrap_or_default());
    }
    format!("({})", cells.join(", "))
}

/// A SQLite case's own query: its source SQL after `WITH input(ordinal, …) AS (VALUES (1, …), …) `.
pub(crate) fn sqlite_query(case: &LoadedCase) -> &str {
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.inputs.iter().map(|input| input.column.name.as_str()));
    let rows = case
        .inputs
        .first()
        .map_or_else(|| ordinal_rows(&case.source_sql), |input| input.cells.len());
    let written: Vec<String> = (0..rows).map(|row| sqlite_row(case, row)).collect();
    let fixture = format!(
        "WITH {INPUT_RELATION}({}) AS (VALUES {}) ",
        names.join(", "),
        written.join(", ")
    );
    case.source_sql
        .strip_prefix(&fixture)
        .unwrap_or(case.source_sql.as_str())
}
