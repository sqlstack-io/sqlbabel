//! Time windows: WINDOW of a timestamp and a literal duration, and WINDOW_TIME of the window it gives.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::sessions::{SESSION_NAME, session_window};
use crate::databricks::conversion::_helpers::functions::structs::struct_type;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    identifier, node_kind, outside_function, refused_function, string_literal,
};
use crate::databricks::conversion::constants::{COLUMN_KIND, DATE_FUNCTION_RULE, FUNCTION_KIND};
use crate::databricks::conversion::models::{DatabricksType, Emitted, StructField};

/// The function placing each row's time in a fixed window.
pub(crate) const WINDOW_NAME: &str = "WINDOW";
/// The function giving the last instant a window holds.
const WINDOW_TIME_NAME: &str = "WINDOW_TIME";
/// The name Databricks gives the window a `GROUP BY` of WINDOW groups by.
pub(crate) const WINDOW_COLUMN: &str = "window";
/// What Databricks raises for a WINDOW duration other than a literal, as recorded.
const WINDOW_LITERAL_ERROR: &str =
    "The duration and time inputs to window must be an integer, long or string literal.";
/// The units a WINDOW duration may name, each with its microseconds.
const DURATION_UNITS: &[(&str, u64)] = &[
    ("second", 1_000_000),
    ("minute", 60_000_000),
    ("hour", 3_600_000_000),
    ("day", 86_400_000_000),
];
/// The fields of the struct WINDOW returns, in order.
const WINDOW_FIELDS: [&str; 2] = ["start", "end"];

/// The time window function `name` of `args`, WINDOW, WINDOW_TIME or SESSION_WINDOW; `None` for any other name.
pub(crate) fn bucket_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let convert: fn(&[Value], Site<'_>) -> Result<Emitted, Refusal> = match name {
        WINDOW_NAME => window,
        WINDOW_TIME_NAME => window_time,
        SESSION_NAME => session_window,
        _ => return None,
    };
    let _rule = site.log.rule(DATE_FUNCTION_RULE);
    Some(convert(args, site))
}

/// `WINDOW(time, duration)` of a TIMESTAMP or TIMESTAMP_NTZ and a literal duration of whole seconds, minutes, hours or days: the struct of the window's `start` and `end`, the start the time floored to the duration counted from 1970-01-01, NULL for NULL. A time before 1970 raises, as no recording shows its window. Databricks rejects a duration other than a literal. The block calling it drops rows whose time is NULL, as [`window_calls`] finds them.
fn window(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [time, duration] = args else {
        return Err(refused_function(
            WINDOW_NAME,
            "no rule converts WINDOW of other than a time and a duration".to_owned(),
        ));
    };
    let Some(text) = string_literal(duration) else {
        return Err(outside_function(
            WINDOW_NAME,
            WINDOW_LITERAL_ERROR.to_owned(),
        ));
    };
    let micros = duration_micros(text).ok_or_else(|| {
        refused_function(
            WINDOW_NAME,
            format!("no rule converts WINDOW of the duration '{text}'"),
        )
    })?;
    let time = expression(time, site)?;
    let data_type = match time.data_type {
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => time.data_type,
        other => {
            return Err(refused_function(
                WINDOW_NAME,
                format!("no rule converts WINDOW of {}", other.name()),
            ));
        }
    };
    let t = &time.sql;
    let start = format!("{t} - to_microseconds(epoch_us({t}) % {micros})");
    let [start_name, end_name] = WINDOW_FIELDS;
    let sql = format!(
        "(CASE WHEN {t} IS NULL THEN NULL WHEN epoch_us({t}) < 0 THEN {} \
         ELSE {{'{start_name}': {start}, '{end_name}': {start} + to_microseconds({micros})}} END)",
        raised("WINDOW of a time before 1970, whose window no recording shows Databricks placing")
    );
    let fields = WINDOW_FIELDS.map(|name| (name.to_owned(), data_type));
    Ok(typed(sql, struct_type(&fields)))
}

/// The microseconds of the WINDOW duration `text`, a whole number above zero and a unit of [`DURATION_UNITS`], singular or plural; `None` for any other text.
fn duration_micros(text: &str) -> Option<u64> {
    let lowered = text.trim().to_ascii_lowercase();
    let (count, unit) = lowered.split_once(' ')?;
    let count: u64 = match count.parse() {
        Ok(count) if count > 0 => count,
        Ok(_) | Err(_) => return None,
    };
    let unit = unit.trim();
    let unit = unit.strip_suffix('s').unwrap_or(unit);
    let (_, micros) = DURATION_UNITS.iter().find(|(name, _)| *name == unit)?;
    count.checked_mul(*micros)
}

/// `WINDOW_TIME(window)` of the `window` column a `GROUP BY` of WINDOW gives: the window's end less one microsecond, the last instant it holds, NULL for NULL. Any other argument is refused, as only a window WINDOW made carries the time Databricks reads.
fn window_time(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = || {
        refused_function(
            WINDOW_TIME_NAME,
            "no rule converts WINDOW_TIME of other than the window column a GROUP BY of WINDOW gives"
                .to_owned(),
        )
    };
    let [argument] = args else {
        return Err(refusal());
    };
    let named = match node_kind(argument) {
        Some((COLUMN_KIND, column)) => identifier(column.get("name").unwrap_or(&Value::Null))?
            .eq_ignore_ascii_case(WINDOW_COLUMN),
        _ => false,
    };
    let value = expression(argument, site)?;
    let data_type = match value.data_type {
        DatabricksType::Struct(fields) if named => window_type(fields).ok_or_else(refusal)?,
        _ => return Err(refusal()),
    };
    let [_, end_name] = WINDOW_FIELDS;
    let w = &value.sql;
    Ok(typed(
        format!(
            "(CASE WHEN {w} IS NULL THEN NULL ELSE struct_extract({w}, '{end_name}') - INTERVAL 1 MICROSECOND END)"
        ),
        data_type,
    ))
}

/// The timestamp type of a window's fields, `start` and `end` of one TIMESTAMP or TIMESTAMP_NTZ type; `None` for any other fields.
fn window_type(fields: &[StructField]) -> Option<DatabricksType> {
    let [start, end] = fields else {
        return None;
    };
    let named = [start.name, end.name] == WINDOW_FIELDS;
    let timed = matches!(
        start.data_type,
        DatabricksType::Timestamp | DatabricksType::TimestampNtz
    ) && start.data_type == end.data_type;
    (named && timed).then_some(start.data_type)
}

/// The arguments of each call of the time window function `name` in `node`, outside any subquery, which reads its own rows.
pub(crate) fn window_calls<'a>(node: &'a Value, name: &str) -> Vec<&'a [Value]> {
    match node {
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(kind, payload)| match kind.as_str() {
                "subquery" | "select" => Vec::new(),
                FUNCTION_KIND if called(payload, name) => payload
                    .get("args")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .into_iter()
                    .collect(),
                _ => window_calls(payload, name),
            })
            .collect(),
        Value::Array(items) => items
            .iter()
            .flat_map(|item| window_calls(item, name))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether the function node `payload` calls `name`.
fn called(payload: &Value, name: &str) -> bool {
    payload
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|called| called.eq_ignore_ascii_case(name))
}

/// Whether the GROUP BY item `item` is a bare call of the time window function `name`, which Databricks names [`WINDOW_COLUMN`] for WINDOW and `session_window` for SESSION_WINDOW.
pub(crate) fn window_key(item: &Value, name: &str) -> bool {
    matches!(node_kind(item), Some((FUNCTION_KIND, payload)) if called(payload, name))
}
