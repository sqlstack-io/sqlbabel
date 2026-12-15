//! `replay_on_engine`: run SQL in a fresh DuckDB, through Python when it calls Python functions.

use crate::replay::_helpers::query::query;
use duckdb::Connection;
use sqlbabel_compare::values::models::ResultSet;

use crate::replay::_helpers::python_replay::python_replay;
use crate::replay::models::{PythonReplay, ReplaySettings};

/// `setup` then `sql` in a new single-threaded in-memory database with `settings`, or the error.
pub fn replay_on_engine(
    (setup, sql): (&[String], &str),
    python: Option<&PythonReplay>,
    settings: &ReplaySettings,
) -> Result<ResultSet, String> {
    if let Some(python) = python.filter(|python| !python.functions.is_empty()) {
        return python_replay((setup, sql), python, settings);
    }
    let connection = Connection::open_in_memory().map_err(|error| error.to_string())?;
    connection
        .execute_batch(&format!(
            "SET TimeZone = '{}'; SET default_null_order = '{}'; SET threads = 1;",
            settings.time_zone.replace('\'', "''"),
            settings.null_order.replace('\'', "''")
        ))
        .map_err(|error| error.to_string())?;
    for statement in setup {
        connection
            .execute_batch(statement)
            .map_err(|error| error.to_string())?;
    }
    query(&connection, sql)
}
