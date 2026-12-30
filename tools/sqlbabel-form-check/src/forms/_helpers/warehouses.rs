//! The warehouses a tree is written for.

use sqlbabel_tree::writing::models::Warehouse;

/// Each warehouse by the name requirements use.
pub(crate) const WAREHOUSES: [(&str, Warehouse); 6] = [
    ("snowflake", Warehouse::Snowflake),
    ("databricks", Warehouse::Databricks),
    ("bigquery", Warehouse::BigQuery),
    ("postgres", Warehouse::Postgres),
    ("clickhouse", Warehouse::ClickHouse),
    ("duckdb", Warehouse::DuckDb),
];
