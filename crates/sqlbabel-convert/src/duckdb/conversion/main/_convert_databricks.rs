//! Convert a self-contained DuckDB query to Databricks SQL.

use crate::analysis::main::conversion_depth::conversion_depth;
use sqlbabel_blocks::macros::constants::{DECIMAL_QUOTIENT_V2, JSON_CHECKED_V7};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::databricks::parse_strict;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::json_types::json_query;
use crate::duckdb::conversion::_helpers::databricks::query::query;
use crate::duckdb::conversion::_helpers::databricks::session::session;
use crate::duckdb::conversion::_helpers::databricks::variance::quotient_query;
use crate::duckdb::conversion::_helpers::queries::declared::declared_query;
use crate::duckdb::conversion::_helpers::support::tree::refused;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::Converted;
use sqlbabel_syntax::tokens::models::Dialect;

/// Read exactly one query in each dialect, refusing any unconverted clause; step calls lower only when `steps` says a reader's site table placed them.
pub(in crate::duckdb) fn convert_databricks(
    tree: &Expression,
    tables: Option<&serde_json::Map<String, serde_json::Value>>,
    (helper, steps): (Option<&str>, bool),
) -> Result<Converted, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            "query exceeds the conversion depth limit".to_owned(),
        ));
    }
    let node =
        serde_json::to_value(tree).map_err(|error| refused("statement", error.to_string()))?;
    let mut log = ProvenanceLog::default();
    if steps {
        log.allow_step_calls();
    }
    let (sql, columns) = if helper == Some(DECIMAL_QUOTIENT_V2) {
        quotient_query(&node, &log)?
    } else if let Some(helper) = helper {
        match json_query(&node, helper, &log) {
            Ok(result) => result,
            Err(refusal) if helper == JSON_CHECKED_V7 => {
                log = ProvenanceLog::default();
                if steps {
                    log.allow_step_calls();
                }
                query(&node, &log).map_err(|_| refusal)?
            }
            Err(refusal) => return Err(refusal),
        }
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
