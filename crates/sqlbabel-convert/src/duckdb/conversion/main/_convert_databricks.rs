//! Convert a self-contained DuckDB query to Databricks SQL.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::databricks::parse_strict;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::databricks::query::query;
use crate::duckdb::conversion::_helpers::databricks::session::session;
use crate::duckdb::conversion::_helpers::databricks::variance::variance_query;
use crate::duckdb::conversion::_helpers::queries::declared::declared_query;
use crate::duckdb::conversion::_helpers::support::tree::refused;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::Converted;
use sqlbabel_syntax::tokens::models::Dialect;

/// Read exactly one query in each dialect, refusing any unconverted clause.
pub(in crate::duckdb) fn convert_databricks(
    tree: &Expression,
    tables: Option<&serde_json::Map<String, serde_json::Value>>,
    quotient: bool,
) -> Result<Converted, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            "query exceeds the conversion depth limit".to_owned(),
        ));
    }
    let node =
        serde_json::to_value(tree).map_err(|error| refused("statement", error.to_string()))?;
    let log = ProvenanceLog::default();
    let (sql, columns) = if quotient {
        variance_query(&node, &log)?
    } else {
        match session(&node)? {
            Some(sql) => (sql, Vec::new()),
            None => match tables
                .and_then(|tables| declared_query(&node, tables, (&log, Dialect::Databricks)))
            {
                Some(result) => {
                    let (sql, columns, _) = result?;
                    (sql, columns)
                }
                None => query(&node, &log)?,
            },
        }
    };
    let parsed = parse_strict(&sql)
        .map_err(|error| refused("statement", format!("Databricks parse failed: {error:?}")))?;
    if !parsed.gaps.is_empty() || parsed.statements.len() != 1 {
        return Err(refused(
            "statement",
            "Databricks must read one complete query".to_owned(),
        ));
    }
    Ok(Converted {
        sql,
        columns,
        setup: Vec::new(),
        warning: None,
        provenance: log.finish(),
    })
}
