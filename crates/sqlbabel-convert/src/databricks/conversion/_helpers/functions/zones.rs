//! Zone functions: FROM_UTC_TIMESTAMP, TO_UTC_TIMESTAMP and CONVERT_TIMEZONE, for zones always at offset zero and, where the divergence `zone_rules` is allowed, region names ICU reads as Java does.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::UTC_ZONE_NAMES;
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};
use crate::databricks::zones::constants::{REGION_LOOKUP, UNREAD_ZONE_ERROR, ZONE_HISTORY_ERROR};
use crate::databricks::zones::main::_zone_rules_allowed::zone_rules_allowed;

/// Text that might name a zone to Java's `ZoneId.of` once control characters and spaces at its ends are trimmed: a region ID, an offset with or without a `UTC`, `GMT` or `UT` prefix, or `Z`; other text is no zone.
const ZONE_SHAPED_TEXT: &str =
    r"[\x00-\x20]*([A-Za-z][A-Za-z0-9~/._+-]+|(UTC|GMT|UT)[+-][0-9:]+|[+-][0-9:]+|Z)[\x00-\x20]*";
/// What a raise for text that names no zone says after the rejected-argument fragment; Databricks raises INVALID_TIMEZONE.
const INVALID_ZONE_ERROR: &str = "the text names no time zone";
/// ICU's region names that no tz database Java reads holds any longer, as a regular expression over a whole name.
const ICU_ONLY_REGION_NAMES: &str = "SystemV/.*|Canada/East-Saskatchewan|US/Pacific-New";
/// The first instant a region name converts at: tz database releases agree on each region's rules from 1970 on, and earlier differ for regions that later became links.
const ZONE_HISTORY_START: &str = "TIMESTAMPTZ '1970-01-01 00:00:00+00'";
/// The hours a wall-clock time is moved back to read it before a zone's clocks go back. A region name raises unless the instant one day before the value is from 1970 on, and 8 hours back at the widest offset of 14 hours stays within that day, so every reading is from 1970 on, where the largest fall-back is Antarctica/Vostok's 7 hours on 1994-02-01. Earlier, ICU's data holds fall-backs of a whole day, such as Alaska's in 1867, which BigQuery's 24 hours cover.
const SHIFT_HOURS: u8 = 8;

/// The rewrite of the zone function `name`.
pub(crate) fn zone_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "FROM_UTC_TIMESTAMP" => from_utc,
        "TO_UTC_TIMESTAMP" => to_utc,
        "CONVERT_TIMEZONE" => converted,
        _ => return None,
    };
    Some(rewrite)
}

/// The SQL of `zone` as ICU names it: `'UTC'` for a zone always at offset zero, else the region name itself; `None` for a literal zone always at offset zero, which shifts nothing, and for a zone that is no text, which `zone_check` always raises for.
fn icu_zone(zone: &Emitted) -> Option<String> {
    let z = &zone.sql;
    if zone.data_type != DatabricksType::String {
        return None;
    }
    match &zone.literal {
        Some(Literal::Text(name)) if UTC_ZONE_NAMES.contains(&name.as_str()) => None,
        Some(Literal::Text(_)) => Some(z.clone()),
        _ => Some(format!(
            "(CASE WHEN {z} IN ({}) THEN 'UTC' ELSE {z} END)",
            utc_names()
        )),
    }
}

/// Whether `zone` is text the zone check admits a region name from, read by DuckDB's zone rules: anything but a literal zone always at offset zero, where the divergence `zone_rules` is allowed.
fn reads_region(zone: &Emitted) -> bool {
    zone.data_type == DatabricksType::String && zone_rules_allowed() && !at_offset_zero(zone)
}

/// Whether the zone function `name` of `values` reads a region name by DuckDB's zone rules, relying on `zone_rules`: FROM_UTC_TIMESTAMP's and TO_UTC_TIMESTAMP's zone, CONVERT_TIMEZONE's target and any source.
pub(crate) fn reads_zone_rules(name: &str, values: &[Emitted]) -> bool {
    let zones = match (name, values) {
        ("FROM_UTC_TIMESTAMP" | "TO_UTC_TIMESTAMP", [_, zone]) => std::slice::from_ref(zone),
        ("CONVERT_TIMEZONE", [_, _] | [_, _, _]) => &values[..values.len() - 1],
        _ => &[],
    };
    zones.iter().any(reads_region)
}

/// Whether the zone function `name` of `values` reads the session's time zone, relying on `databricks_session_zone`: CONVERT_TIMEZONE without a source zone, which Databricks takes as the session's and the rewrite as UTC.
pub(crate) fn reads_session_zone(name: &str, values: &[Emitted]) -> bool {
    matches!((name, values), ("CONVERT_TIMEZONE", [_, _]))
}

/// Whether `zone` is a literal name of a zone always at offset zero, which needs no region rules.
fn at_offset_zero(zone: &Emitted) -> bool {
    matches!(&zone.literal, Some(Literal::Text(name)) if UTC_ZONE_NAMES.contains(&name.as_str()))
}

/// The zone names always at offset zero, as a list of DuckDB string literals.
fn utc_names() -> String {
    UTC_ZONE_NAMES
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The `WHEN` clauses that raise unless `zone` is a zone at offset zero or, where the divergence `zone_rules` is allowed, a region name ICU reads as Java does, and for a region name before ZONE_HISTORY_START, read at `instant`; `None` for a type Databricks reads as no zone text: text no zone ID can be raises as Databricks does, other text loudly; a timestamp's text always holds a space, so it is never a zone.
fn zone_check(zone: &Emitted, instant: &str, result: &str) -> Option<String> {
    let z = &zone.sql;
    let invalid = format!("CAST(error('{ARGUMENT_REJECTED}: {INVALID_ZONE_ERROR}') AS {result})");
    match zone.data_type {
        DatabricksType::String if !reads_region(zone) => Some(format!(
            "WHEN {z} NOT IN ({}) THEN CASE WHEN NOT regexp_full_match({z}, '{ZONE_SHAPED_TEXT}') \
             THEN {invalid} ELSE CAST(error('{UNREAD_ZONE_ERROR}') AS {result}) END",
            utc_names()
        )),
        DatabricksType::String => {
            let names = utc_names();
            Some(format!(
                "WHEN {z} NOT IN ({names}) AND NOT (strpos({z}, '/') > 0 \
                 AND {z} IN ({REGION_LOOKUP}) \
                 AND NOT regexp_full_match({z}, '{ICU_ONLY_REGION_NAMES}')) \
                 THEN CASE WHEN NOT regexp_full_match({z}, '{ZONE_SHAPED_TEXT}') \
                 THEN {invalid} ELSE CAST(error('{UNREAD_ZONE_ERROR}') AS {result}) END \
                 WHEN {z} NOT IN ({names}) AND {instant} < {ZONE_HISTORY_START} \
                 THEN CAST(error('{ZONE_HISTORY_ERROR}') AS {result})"
            ))
        }
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(format!("WHEN TRUE THEN {invalid}"))
        }
        _ => None,
    }
}

/// `value` as `result`, NULL when any of `values` is NULL, after each zone of `zones` is checked in order, a region name at the instant it is read at.
fn zoned(
    values: &[&Emitted],
    zones: &[(&Emitted, String)],
    value: String,
    result: DatabricksType,
) -> Option<Emitted> {
    let name = result.duckdb_name();
    let mut checks: Vec<String> = Vec::with_capacity(zones.len());
    for (zone, instant) in zones {
        checks.push(zone_check(zone, instant, &name)?);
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

/// The instant the wall-clock `local` names in the ICU zone `zone`, as Java's `atZone` reads it: a time repeated when clocks go back is its earlier instant, and a time skipped when they go forward is moved later by the shift, as ICU reads it.
fn zoned_instant(zone: &str, local: &str) -> String {
    let earlier = format!(
        "timezone({zone}, {local} - INTERVAL {SHIFT_HOURS} HOUR) + INTERVAL {SHIFT_HOURS} HOUR"
    );
    format!(
        "least(timezone({zone}, {local}), CASE WHEN timezone({zone}, {earlier}) = {local} THEN {earlier} END)"
    )
}

/// `FROM_UTC_TIMESTAMP(ts, zone)`: the instant whose UTC wall clock is the wall clock of `ts` in `zone`.
fn from_utc(values: &[Emitted]) -> Option<Emitted> {
    let [ts, zone] = values else { return None };
    let ts = timestamp(ts)?;
    let instant = as_type(ts, DatabricksType::Timestamp);
    let value = match icu_zone(zone) {
        Some(z) => format!("timezone('UTC', timezone({z}, {instant}))"),
        None => instant.clone(),
    };
    zoned(
        &[ts, zone],
        &[(zone, instant)],
        value,
        DatabricksType::Timestamp,
    )
}

/// `TO_UTC_TIMESTAMP(ts, zone)`: the instant the UTC wall clock of `ts` names in `zone`.
fn to_utc(values: &[Emitted]) -> Option<Emitted> {
    let [ts, zone] = values else { return None };
    let ts = timestamp(ts)?;
    let instant = as_type(ts, DatabricksType::Timestamp);
    let value = match icu_zone(zone) {
        Some(z) => zoned_instant(&z, &format!("timezone('UTC', {instant})")),
        None => instant.clone(),
    };
    zoned(
        &[ts, zone],
        &[(zone, format!("({instant} - INTERVAL 1 DAY)"))],
        value,
        DatabricksType::Timestamp,
    )
}

/// `CONVERT_TIMEZONE([source,] target, ts)`: the wall clock in `target` of the instant `ts`'s wall clock names in `source`, read as UTC when it is omitted, where Databricks reads the session's zone (see `reads_session_zone`).
fn converted(values: &[Emitted]) -> Option<Emitted> {
    let (source, target, ts) = match values {
        [target, ts] => (None, target, ts),
        [source, target, ts] => (Some(source), target, ts),
        _ => return None,
    };
    let ts = timestamp(ts)?;
    let local = as_type(ts, DatabricksType::TimestampNtz);
    let near = format!("(timezone('UTC', {local}) - INTERVAL 1 DAY)");
    let value = match (source.and_then(icu_zone), icu_zone(target)) {
        (None, None) => local,
        (source_zone, target_zone) => {
            let instant = match source_zone {
                Some(z) => zoned_instant(&z, &local),
                None => format!("timezone('UTC', {local})"),
            };
            let z = target_zone.unwrap_or_else(|| "'UTC'".to_string());
            format!("timezone({z}, {instant})")
        }
    };
    let mut all: Vec<&Emitted> = source.into_iter().collect();
    all.extend([target, ts]);
    let zones: Vec<(&Emitted, String)> = source
        .into_iter()
        .chain([target])
        .map(|zone| (zone, near.clone()))
        .collect();
    zoned(&all, &zones, value, DatabricksType::TimestampNtz)
}
