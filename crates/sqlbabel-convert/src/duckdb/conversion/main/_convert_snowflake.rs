//! Convert a self-contained DuckDB query to Snowflake SQL.

use crate::analysis::main::conversion_depth::conversion_depth;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::parse_strict;
use sqlbabel_syntax::{Dialect, Expression, ParseOptions};

use crate::duckdb::conversion::_helpers::queries::declared::declared_query;
use crate::duckdb::conversion::_helpers::queries::snowflake::query;
use crate::duckdb::conversion::_helpers::support::tree::refused;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::Converted;

pub(in crate::duckdb) fn convert_snowflake(
    tree: &Expression,
    tables: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Result<Converted, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            "query exceeds the conversion depth limit".to_owned(),
        ));
    }
    let node =
        serde_json::to_value(tree).map_err(|error| refused("statement", error.to_string()))?;
    let log = ProvenanceLog::default();
    let (sql, columns) =
        match tables.and_then(|tables| declared_query(&node, tables, (&log, Dialect::Snowflake))) {
            Some(result) => {
                let (sql, columns, _) = result?;
                (sql, columns)
            }
            None => query(&node, &log)?,
        };
    if !parse_strict(&sql, Dialect::Snowflake, &ParseOptions::default())
        .is_ok_and(|statements| statements.len() == 1)
    {
        return Err(refused(
            "statement",
            "Snowflake must read one complete query".to_owned(),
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
