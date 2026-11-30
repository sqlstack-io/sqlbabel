//! `replay_reading_clock`: run a clock case's SQL in a fresh DuckDB, reading DuckDB's clock in separate statements just before and after it.

use duckdb::Connection;
use sqlbabel_compare::values::models::ResultSet;

use crate::replay::models::{ClockedReplay, ReplaySettings};

/// DuckDB's clock in microseconds since 1970-01-01 00:00:00 UTC: `now()` is the start of the statement's own transaction, and each statement here commits alone.
const CLOCK_READING_SQL: &str = "SELECT epoch_us(now())";

/// `setup`, a clock reading, `sql`, then another reading, in a new single-threaded in-memory database with `settings`, or the error.
pub fn replay_reading_clock(
    (setup, sql): (&[String], &str),
    settings: &ReplaySettings,
) -> Result<ClockedReplay, String> {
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
    let reading = || {
        connection
            .query_row(CLOCK_READING_SQL, [], |row| row.get::<_, i64>(0))
            .map_err(|error| format!("reading DuckDB's clock failed: {error}"))
    };
    let before_micros = reading()?;
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let arrow = statement
        .query_arrow([])
        .map_err(|error| error.to_string())?;
    let schema = arrow.get_schema();
    let batches: Vec<arrow::record_batch::RecordBatch> = arrow.collect();
    drop(statement);
    let after_micros = reading()?;
    Ok(ClockedReplay {
        rows: ResultSet { schema, batches },
        before_micros,
        after_micros,
    })
}
