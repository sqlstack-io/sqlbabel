//! `members_query`: a converted query collecting each group's values where it picks any one of them.

use duckdb::Connection;
use serde_json::Value;

use crate::replay::_helpers::member_columns::{renamed, renamed_result_columns};
use crate::replay::constants::MEMBER_FUNCTION;

/// `sql` with each `any_value` result column collecting its group's values with `list`; never run.
pub fn members_query(sql: &str) -> Result<String, String> {
    let connection = Connection::open_in_memory().map_err(|error| error.to_string())?;
    let serialized: String = connection
        .query_row("SELECT json_serialize_sql(?)", [sql], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    let mut parsed: Value = serde_json::from_str(&serialized).map_err(|error| error.to_string())?;
    if parsed.get("error").and_then(Value::as_bool) != Some(false) {
        let message = parsed
            .get("error_message")
            .and_then(Value::as_str)
            .unwrap_or("no message");
        return Err(format!("DuckDB cannot serialise the query: {message}"));
    }
    let (_, calls) = renamed(parsed.clone());
    if calls == 0 {
        return Err(format!("the query calls no {MEMBER_FUNCTION}"));
    }
    let single = parsed
        .get("statements")
        .and_then(Value::as_array)
        .is_some_and(|statements| statements.len() == 1);
    let selected = match parsed.pointer_mut("/statements/0/node").filter(|_| single) {
        Some(slot) => {
            let (node, count) = renamed_result_columns(slot.take());
            *slot = node;
            count
        }
        None => 0,
    };
    if selected != calls {
        return Err(format!(
            "{MEMBER_FUNCTION} is not a whole result column of the outer SELECT everywhere it is called"
        ));
    }
    connection
        .query_row(
            "SELECT json_deserialize_sql(?)",
            [parsed.to_string()],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())
}
