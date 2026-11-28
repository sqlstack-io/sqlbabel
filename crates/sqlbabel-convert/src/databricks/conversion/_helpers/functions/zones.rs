//! Zone functions: FROM_UTC_TIMESTAMP, TO_UTC_TIMESTAMP and CONVERT_TIMEZONE, for zones always at offset zero.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    INVALID_ZONE_ERROR, UNREAD_ZONE_ERROR, UTC_ZONE_NAMES, ZONE_SHAPED_TEXT,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the zone function `name`.
pub(crate) fn zone_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "FROM_UTC_TIMESTAMP" | "TO_UTC_TIMESTAMP" => shifted,
        "CONVERT_TIMEZONE" => converted,
        _ => return None,
    };
    Some(rewrite)
}

/// The `WHEN` clause that raises unless `zone` is a zone at offset zero, `None` for a type Databricks reads as no zone text: text no zone ID can be raises as Databricks does, other text loudly; a timestamp's text always holds a space, so it is never a zone.
fn zone_check(zone: &Emitted, result: &str) -> Option<String> {
    let z = &zone.sql;
    let invalid = format!("CAST(error('{ARGUMENT_REJECTED}: {INVALID_ZONE_ERROR}') AS {result})");
    match zone.data_type {
        DatabricksType::String => {
            let names = UTC_ZONE_NAMES
                .iter()
                .map(|name| format!("'{name}'"))
                .collect::<Vec<_>>()
                .join(", ");
            Some(format!(
                "WHEN {z} NOT IN ({names}) THEN CASE WHEN NOT regexp_full_match({z}, '{ZONE_SHAPED_TEXT}') \
                 THEN {invalid} ELSE CAST(error('{UNREAD_ZONE_ERROR}') AS {result}) END"
            ))
        }
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(format!("WHEN TRUE THEN {invalid}"))
        }
        _ => None,
    }
}

/// `value` as `result`, NULL when any of `values` is NULL, after each zone of `zones` is checked in order.
fn zoned(
    values: &[&Emitted],
    zones: &[&Emitted],
    value: String,
    result: DatabricksType,
) -> Option<Emitted> {
    let name = result.duckdb_name();
    let mut checks: Vec<String> = Vec::with_capacity(zones.len());
    for zone in zones {
        checks.push(zone_check(zone, &name)?);
    }
    let nulls = values
        .iter()
        .map(|value| format!("{} IS NULL", value.sql))
        .collect::<Vec<_>>()
        .join(" OR ");
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS {name}) {} ELSE {value} END)",
            checks.join(" ")
        ),
        result,
    ))
}

/// A timestamp argument, `None` for another type.
fn timestamp(value: &Emitted) -> Option<&Emitted> {
    matches!(
        value.data_type,
        DatabricksType::Timestamp | DatabricksType::TimestampNtz
    )
    .then_some(value)
}

/// `FROM_UTC_TIMESTAMP(ts, zone)` or `TO_UTC_TIMESTAMP(ts, zone)`: the same instant for a zone at offset zero.
fn shifted(values: &[Emitted]) -> Option<Emitted> {
    let [ts, zone] = values else { return None };
    let ts = timestamp(ts)?;
    zoned(
        &[ts, zone],
        &[zone],
        as_type(ts, DatabricksType::Timestamp),
        DatabricksType::Timestamp,
    )
}

/// `CONVERT_TIMEZONE([source,] target, ts)`: the wall-clock time in the UTC session's zone, as both zones are at offset zero.
fn converted(values: &[Emitted]) -> Option<Emitted> {
    let (zones, ts): (Vec<&Emitted>, &Emitted) = match values {
        [target, ts] => (vec![target], ts),
        [source, target, ts] => (vec![source, target], ts),
        _ => return None,
    };
    let ts = timestamp(ts)?;
    let mut all: Vec<&Emitted> = zones.clone();
    all.push(ts);
    zoned(
        &all,
        &zones,
        as_type(ts, DatabricksType::TimestampNtz),
        DatabricksType::TimestampNtz,
    )
}
