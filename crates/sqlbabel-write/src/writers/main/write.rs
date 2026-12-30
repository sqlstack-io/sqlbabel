//! `write`: a tree as one warehouse's SQL.

use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::main::write_sql::write_sql;
use sqlbabel_tree::writing::models::Warehouse;

/// Writes `node` for `warehouse` with that warehouse's recipes, or refuses.
pub fn write(node: &Node, warehouse: Warehouse) -> Result<String, Refusal> {
    let recipe = match warehouse {
        Warehouse::Snowflake => sqlbabel_write_snowflake::recipes::main::recipe::recipe,
        Warehouse::Databricks => sqlbabel_write_databricks::recipes::main::recipe::recipe,
        Warehouse::BigQuery => sqlbabel_write_bigquery::recipes::main::recipe::recipe,
        Warehouse::Postgres => sqlbabel_write_postgres::recipes::main::recipe::recipe,
        Warehouse::ClickHouse => sqlbabel_write_clickhouse::recipes::main::recipe::recipe,
        Warehouse::DuckDb => sqlbabel_write_duckdb::recipes::main::recipe::recipe,
    };
    write_sql(node, warehouse, recipe)
}
