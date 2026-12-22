//! `toUnixTimestamp64Second`, `Milli`, `Micro` and `Nano`: a `DateTime64`'s ticks since 1970 in the unit, truncated toward zero; and `EXTRACT(part FROM date)`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::time_zone;
use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::raise;
use crate::clickhouse::conversion::_helpers::functions::numbers::exactly;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, outside, outside_function, understood,
};
use crate::clickhouse::conversion::constants::{
    CONVERSION_RULE, DATETIME64_RANGE, MILLISECOND_DIGITS,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// A date function by name, `None` for a name no rule here converts.
pub(crate) fn date_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let digits = match name {
        "fromUnixTimestamp64Second" => return Some(from_ticks(name, 0, arguments, site)),
        "fromUnixTimestamp64Milli" => return Some(from_ticks(name, 3, arguments, site)),
        "fromUnixTimestamp64Micro" => return Some(from_ticks(name, 6, arguments, site)),
        "toUnixTimestamp64Second" => 0,
        "toUnixTimestamp64Milli" => 3,
        "toUnixTimestamp64Micro" => 6,
        "toUnixTimestamp64Nano" => 9,
        _ => return None,
    };
    Some(unix_timestamp(name, digits, arguments, site))
}

/// Unix ticks denote an instant even when a zone changes how ClickHouse displays it.
fn from_ticks(
    name: &str,
    precision: u8,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let wrong = || {
        outside_function(
            name,
            "expected Int64 ticks and an optional constant time zone".to_owned(),
        )
    };
    let (value, rest) = arguments.split_first().ok_or_else(wrong)?;
    if value.data_type != ClickHouseType::integer(true, 64) || rest.iter().any(|arg| arg.nullable) {
        return Err(wrong());
    }
    let (zone, []) = time_zone(name, rest)? else {
        return Err(wrong());
    };
    let _rule = site.log.rule(CONVERSION_RULE);
    let scale = 10_i64.pow(6 - u32::from(precision));
    let (min, max) = DATETIME64_RANGE;
    let micros = format!("(CAST({} AS HUGEINT) * {scale})", value.sql);
    let target = ClickHouseType::DateTime64 { precision };
    let error = raise(
        "no rule reads Unix ticks outside the DateTime64 range",
        target,
    );
    let instant = format!(
        "CASE WHEN {micros} NOT BETWEEN epoch_us(TIMESTAMP '{min}') AND epoch_us(TIMESTAMP '{max}.999999') THEN {error} ELSE make_timestamp(CAST({micros} AS BIGINT)) END"
    );
    let (sql, data_type) = match zone {
        Some(zone) => (
            format!("timezone('UTC', {instant})"),
            ClickHouseType::ZonedDateTime64 { precision, zone },
        ),
        None => (instant, target),
    };
    Ok(Emitted::typed(sql, data_type, value.nullable))
}

/// The ticks of `10^-digits` seconds since 1970 an `Int64` holds, truncated toward zero as ClickHouse divides; nanoseconds past `Int64` raise in both engines.
fn unix_timestamp(
    name: &str,
    digits: u8,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let ClickHouseType::DateTime64 { precision } = value.data_type else {
        return Err(outside_function(
            name,
            format!("no rule takes {name} of {}", value.data_type.written()),
        ));
    };
    let _rule = site.log.rule(CONVERSION_RULE);
    let x = &value.sql;
    let sql = match digits {
        9 => format!("(epoch_us({x}) * 1000)"),
        6 => format!("epoch_us({x})"),
        3 if precision <= MILLISECOND_DIGITS => format!("epoch_ms({x})"),
        3 => format!("(epoch_us({x}) // 1000)"),
        _ => format!("(epoch_us({x}) // 1000000)"),
    };
    Ok(Emitted::typed(
        sql,
        ClickHouseType::integer(true, 64),
        value.nullable,
    ))
}

/// `EXTRACT(part FROM x)` of a `Date`, `Date32` or `DateTime`: ClickHouse's `toYear`, a `UInt16`, or `toMonth`, `toDayOfMonth`, `toHour`, `toMinute` and `toSecond`, each a `UInt8`; the clock parts of a `DateTime` only.
pub(crate) fn extract(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let extract = understood(payload, "extract", &["this", "field"])?;
    let value = expression(field(extract, "this"), site)?;
    let clock = matches!(value.data_type, ClickHouseType::DateTime);
    let dated = clock
        || matches!(
            value.data_type,
            ClickHouseType::Date | ClickHouseType::Date32
        );
    let part = match (field(extract, "field").as_str(), clock) {
        (Some("Year"), _) => ("year", 16),
        (Some("Month"), _) => ("month", 8),
        (Some("Day"), _) => ("day", 8),
        (Some("Hour"), true) => ("hour", 8),
        (Some("Minute"), true) => ("minute", 8),
        (Some("Second"), true) => ("second", 8),
        _ => ("", 0),
    };
    if !dated || part.1 == 0 {
        return Err(outside(
            "extract",
            format!(
                "no rule extracts this part of {}",
                value.data_type.written()
            ),
        ));
    }
    let _rule = site.log.rule(CONVERSION_RULE);
    let data_type = ClickHouseType::integer(false, part.1);
    Ok(Emitted::typed(
        format!(
            "CAST({}({}) AS {})",
            part.0,
            value.sql,
            data_type.duckdb_name()
        ),
        data_type,
        value.nullable,
    ))
}
