//! The source SQL of a case recorded on BigQuery: the input rows as a `UNION ALL` of `SELECT`s, BigQuery having no `VALUES`.

use crate::cases::main::case_query::case_query;
use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN};

/// `WITH input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL SELECT 2, CAST(v AS T) ...) <query>`.
pub(crate) fn union_source_sql(case: &CaseDefinition, spelling: Spelling) -> String {
    let body: String = case_query(case, spelling);
    if case.rows.is_empty() {
        return body;
    }
    let mut selects: Vec<String> = Vec::with_capacity(case.rows.len());
    for (index, row) in case.rows.iter().enumerate() {
        let first = index == 0;
        let mut cells: Vec<String> = vec![match first {
            true => format!("{} AS {ORDINAL_COLUMN}", index + 1),
            false => (index + 1).to_string(),
        }];
        for (value, column) in row.iter().zip(&case.columns) {
            let cast = format!("CAST({value} AS {})", column.data_type);
            cells.push(match first {
                true => format!("{cast} AS {}", column.name),
                false => cast,
            });
        }
        selects.push(format!("SELECT {}", cells.join(", ")));
    }
    format!(
        "WITH {INPUT_RELATION} AS ({}) {body}",
        selects.join(" UNION ALL ")
    )
}
