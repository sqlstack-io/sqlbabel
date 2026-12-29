//! Convert DuckDB queries with project table declarations.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::analysis::_helpers::analyze_with::analyze_with;
#[cfg(feature = "databricks")]
use crate::duckdb::analysis::main::_databricks_query::databricks_query;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::main::_convert_clickhouse::convert_clickhouse;
use crate::duckdb::conversion::main::_convert_snowflake::convert_snowflake;
use crate::duckdb::conversion::main::_convert_statement::convert_statement;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;

/// Bind physical relations against ordered source columns and check the target SQL.
pub fn analyze_project(
    sql: &str,
    tables: &Map<String, Value>,
    (target, options): (Dialect, DuckdbOptions),
) -> Result<Converted, Refusal> {
    #[cfg(feature = "clickhouse")]
    if target == Dialect::ClickHouse {
        return analyze_with(sql, |tree| {
            convert_clickhouse(tree, Some(tables), options.steps)
        });
    }
    #[cfg(feature = "databricks")]
    if target == Dialect::Databricks {
        return databricks_query(sql, (Some(tables), options.steps));
    }
    analyze_with(sql, |statement| match target {
        Dialect::BigQuery => convert_statement(statement, options, Some(tables)),
        Dialect::Snowflake => convert_snowflake(statement, Some(tables)),
        _ => Err(missing(
            Construct::new(ConstructFamily::Node, "statement"),
            format!("unsupported DuckDB target {target:?}"),
        )),
    })
}
