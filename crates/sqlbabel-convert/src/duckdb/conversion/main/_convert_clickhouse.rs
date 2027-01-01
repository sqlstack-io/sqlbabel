//! Convert one closed DuckDB query and check that ClickHouse reads it whole.

use crate::analysis::main::conversion_depth::conversion_depth;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::clickhouse::parse::main::parse::parse;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::queries::clickhouse::query;
use crate::duckdb::conversion::_helpers::support::tree::refused;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::Converted;

/// Convert a self-contained query for the UTC ClickHouse writer profile, lowering step calls only when `steps` says a reader's site table placed them.
pub(in crate::duckdb) fn convert_clickhouse(
    tree: &Expression,
    steps: bool,
) -> Result<Converted, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            "query exceeds the conversion depth limit".to_owned(),
        ));
    }
    let node = serde_json::to_value(tree).map_err(|e| refused("statement", e.to_string()))?;
    let log = ProvenanceLog::default();
    if steps {
        log.allow_step_calls();
    }
    let (sql, columns) = query(&node, &log)?;
    if !parse(&sql).is_ok_and(|p| p.gaps.is_empty() && p.statements.len() == 1) {
        return Err(refused(
            "statement",
            "ClickHouse must read one complete query".to_owned(),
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
