//! `column_type`: what a source column becomes on another warehouse.

use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::tree::models::ColumnType;
use sqlbabel_tree::writing::models::Warehouse;

/// The type `warehouse` keeps a whole-number column in, which every recipe counts on. `None` when it has none that holds every value.
pub fn column_type(kind: WholeType, warehouse: Warehouse) -> Option<ColumnType> {
    match warehouse {
        Warehouse::Snowflake => {
            sqlbabel_write_snowflake::recipes::main::column_type::column_type(kind)
        }
        Warehouse::Databricks => {
            sqlbabel_write_databricks::recipes::main::column_type::column_type(kind)
        }
        Warehouse::BigQuery => {
            sqlbabel_write_bigquery::recipes::main::column_type::column_type(kind)
        }
        Warehouse::Postgres => {
            sqlbabel_write_postgres::recipes::main::column_type::column_type(kind)
        }
        Warehouse::ClickHouse => {
            sqlbabel_write_clickhouse::recipes::main::column_type::column_type(kind)
        }
        Warehouse::DuckDb => sqlbabel_write_duckdb::recipes::main::column_type::column_type(kind),
    }
}
