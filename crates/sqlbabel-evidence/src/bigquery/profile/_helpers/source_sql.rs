//! The source SQL of a case recorded on BigQuery: the input rows as a `UNION ALL` of `SELECT`s, BigQuery having no `VALUES`.

use crate::cases::main::case_query::case_query;
use crate::cases::models::{CaseDefinition, Spelling};
use crate::constants::{INPUT_RELATION, ORDINAL_COLUMN};

/// `WITH input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL SELECT 2, CAST(v AS T) ...) <query>`; a query's
/// own leading `WITH [RECURSIVE]` joins that one, since BigQuery reads a second `WITH` as an error.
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
    let fixture = format!("{INPUT_RELATION} AS ({})", selects.join(" UNION ALL "));
    match leading_with(&body) {
        Some((recursive, rest)) => format!("WITH {recursive}{fixture}, {rest}"),
        None => format!("WITH {fixture} {body}"),
    }
}

/// A query's text after its leading `WITH`, and `RECURSIVE ` when that keyword follows it.
fn leading_with(query: &str) -> Option<(&'static str, &str)> {
    let (keyword, rest) = query.trim().split_once(char::is_whitespace)?;
    if !keyword.eq_ignore_ascii_case("WITH") {
        return None;
    }
    let rest = rest.trim_start();
    match rest.split_once(char::is_whitespace) {
        Some((word, ctes)) if word.eq_ignore_ascii_case("RECURSIVE") => {
            Some(("RECURSIVE ", ctes.trim_start()))
        }
        _ => Some(("", rest)),
    }
}
