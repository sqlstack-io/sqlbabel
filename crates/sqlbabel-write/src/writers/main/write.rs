//! `write`: a tree as one warehouse's SQL.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::main::write_sql::write_sql;
use sqlbabel_tree::writing::models::{Piece, Warehouse};

use crate::writers::_helpers::differences::settle;
use crate::writers::models::{Differences, Target, Written};

/// Writes `node` for `warehouse` with that warehouse's recipes, or refuses. An exact recipe is always used when there is one.
pub fn write(
    node: &Node,
    warehouse: Warehouse,
    differences: Differences,
) -> Result<Written, Refusal> {
    let recipe: fn(Operation) -> Option<Vec<Piece>> = match warehouse {
        Warehouse::Snowflake => sqlbabel_write_snowflake::recipes::main::recipe::recipe,
        Warehouse::Databricks => sqlbabel_write_databricks::recipes::main::recipe::recipe,
        Warehouse::BigQuery => sqlbabel_write_bigquery::recipes::main::recipe::recipe,
        Warehouse::Postgres => sqlbabel_write_postgres::recipes::main::recipe::recipe,
        Warehouse::ClickHouse => sqlbabel_write_clickhouse::recipes::main::recipe::recipe,
        Warehouse::DuckDb => sqlbabel_write_duckdb::recipes::main::recipe::recipe,
    };
    let target = Target {
        warehouse,
        recipe,
        differences,
    };
    let (settled, used) = settle(node, target)?;
    Ok(Written {
        sql: write_sql(&settled, warehouse, recipe)?,
        differences: used,
    })
}
