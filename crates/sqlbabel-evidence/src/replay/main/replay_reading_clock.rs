//! `replay_reading_clock`: run a clock case's SQL in a fresh DuckDB, reading DuckDB's clock in separate statements just before and after it.

use crate::replay::_helpers::query::query;
use duckdb::Connection;

use crate::replay::constants::CLOCK_READING_SQL;
use crate::replay::models::{ClockedReplay, ReplaySettings};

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
    let rows = query(&connection, sql)?;
    let after_micros = reading()?;
    Ok(ClockedReplay {
        rows,
        before_micros,
        after_micros,
    })
}
