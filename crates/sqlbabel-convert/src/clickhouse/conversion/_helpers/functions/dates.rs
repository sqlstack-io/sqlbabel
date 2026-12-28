//! Calendar fields, time buckets and signed Unix ticks in the UTC session.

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
    CONVERSION_RULE, DATETIME64_RANGE, MILLISECOND_DIGITS, SESSION_ZONE,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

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
        _ => {
            let result = match arguments {
                [value] => calendar(name, value)?,
                [start, end] if matches!(name, "timeDiff") => difference("second", start, end)?,
                [value, zone]
                    if matches!(
                        name,
                        "toTimeZone"
                            | "toUTCTimestamp"
                            | "to_utc_timestamp"
                            | "fromUTCTimestamp"
                            | "from_utc_timestamp"
                    ) && value.data_type == ClickHouseType::DateTime
                        && !zone.nullable
                        && matches!(&zone.literal, Some(Literal::Text(s)) if s == SESSION_ZONE) =>
                {
                    value.clone()
                }
                [value, pattern]
                    if matches!(
                        name,
                        "formatDateTime" | "DATE_FORMAT" | "formatDateTimeInJodaSyntax"
                    ) =>
                {
                    let Some(Literal::Text(text)) = &pattern.literal else {
                        return None;
                    };
                    if pattern.nullable || value.data_type != ClickHouseType::DateTime {
                        return None;
                    }
                    let format = match (name.ends_with("InJodaSyntax"), text.as_str()) {
                        (true, "yyyy-MM-dd HH:mm:ss") | (false, "%Y-%m-%d %H:%i:%S") => {
                            "%Y-%m-%d %H:%M:%S"
                        }
                        (true, "yyyy-MM-dd") | (false, "%Y-%m-%d") => "%Y-%m-%d",
                        (true, "yyyy") | (false, "%Y") => "%Y",
                        _ => return None,
                    };
                    Emitted::typed(
                        format!("strftime({}, '{format}')", value.sql),
                        ClickHouseType::String,
                        value.nullable,
                    )
                }
                [unit, value] if matches!(name, "dateTrunc" | "DATE_TRUNC" | "dateName") => {
                    let Some(Literal::Text(unit)) = &unit.literal else {
                        return None;
                    };
                    calendar_part(name, unit, value)?
                }
                [value, count] => shift(name, value, count)?,
                [unit, start, end]
                    if matches!(
                        name,
                        "dateDiff"
                            | "DATE_DIFF"
                            | "date_diff"
                            | "timestampDiff"
                            | "TIMESTAMP_DIFF"
                            | "timestamp_diff"
                    ) =>
                {
                    let Some(Literal::Text(unit)) = &unit.literal else {
                        return None;
                    };
                    difference(unit, start, end)?
                }
                _ => return None,
            };
            let _rule = site.log.rule(CONVERSION_RULE);
            return Some(Ok(result));
        }
    };
    Some(unix_timestamp(name, digits, arguments, site))
}

/// The named part is text, while truncation returns a Date for weeks and larger units.
fn calendar_part(name: &str, unit: &str, value: &Emitted) -> Option<Emitted> {
    if matches!(name, "dateName") {
        let field = match unit {
            "year" => "toYear",
            "quarter" => "toQuarter",
            "month" => "monthName",
            "week" => "toISOWeek",
            "day" => "toDayOfMonth",
            "hour" => "toHour",
            "minute" => "toMinute",
            "second" => "toSecond",
            _ => return None,
        };
        let part = calendar(field, value)?;
        return Some(Emitted::typed(
            format!("CAST({} AS VARCHAR)", part.sql),
            ClickHouseType::String,
            part.nullable,
        ));
    }
    let bucket = match unit {
        "year" => "toStartOfYear",
        "quarter" => "toStartOfQuarter",
        "month" => "toStartOfMonth",
        "week" => "toMonday",
        "day" => "toStartOfDay",
        "hour" => "toStartOfHour",
        "minute" => "toStartOfMinute",
        "second" if value.data_type == ClickHouseType::DateTime => return Some(value.clone()),
        _ => return None,
    };
    calendar(bucket, value)
}

/// Count unit boundaries crossed, including Monday boundaries rather than whole seven-day spans.
fn difference(unit: &str, start: &Emitted, end: &Emitted) -> Option<Emitted> {
    if start.data_type != ClickHouseType::DateTime || end.data_type != ClickHouseType::DateTime {
        return None;
    }
    let (a, b) = (&start.sql, &end.sql);
    let sql = match unit {
        "week" => {
            format!("(date_diff('day', date_trunc('week', {a}), date_trunc('week', {b})) // 7)")
        }
        "nanosecond" => format!("(date_diff('second', {a}, {b}) * 1000000000)"),
        "year" | "quarter" | "month" | "day" | "hour" | "minute" | "second" | "millisecond"
        | "microsecond" => format!("date_diff('{unit}', {a}, {b})"),
        _ => return None,
    };
    Some(Emitted::typed(
        sql,
        ClickHouseType::integer(true, 64),
        start.nullable || end.nullable,
    ))
}

/// Invalid fields return the epoch. Days past month end carry into the next month before the DateTime cap.
fn change_part(part: &str, value: &Emitted, count: &Emitted) -> Option<Emitted> {
    let x = &value.sql;
    let n = &count.sql;
    let replace = |unit: &str| format!("{x} + to_{unit}s(CAST({n} AS INTEGER) - {unit}({x}))");
    let (low, high, changed) = match part {
        "Year" => (
            1970,
            u16::MAX,
            format!("make_date({n}, month({x}), 1) + ({x} - date_trunc('month', {x}))"),
        ),
        "Month" => (
            1,
            12,
            format!(
                "date_trunc('year', {x}) + to_months(CAST({n} AS INTEGER) - 1) + ({x} - date_trunc('month', {x}))"
            ),
        ),
        "Day" => (1, 31, replace("day")),
        "Hour" => (0, 23, replace("hour")),
        "Minute" => (0, 59, replace("minute")),
        "Second" => (0, 59, replace("second")),
        _ => return None,
    };
    Some(Emitted::typed(
        format!(
            "CASE WHEN {x} IS NULL OR {n} IS NULL THEN NULL WHEN {n} BETWEEN {low} AND {high} THEN least(TIMESTAMP '2106-02-07 06:28:15', {changed}) ELSE TIMESTAMP '1970-01-01' END"
        ),
        ClickHouseType::DateTime,
        value.nullable || count.nullable,
    ))
}

/// UTC DateTime wraps at 32 bits. Byte counts keep even week shifts inside the calendar table.
fn shift(name: &str, value: &Emitted, count: &Emitted) -> Option<Emitted> {
    let supported = match name {
        "changeYear" => count.data_type == ClickHouseType::integer(false, 16),
        _ => count.data_type.bits() == Some(8),
    };
    if value.data_type != ClickHouseType::DateTime || !supported {
        return None;
    }
    if let Some(part) = name.strip_prefix("change") {
        return change_part(part, value, count);
    }
    let (sign, unit) = if let Some(unit) = name.strip_prefix("add") {
        (1, unit)
    } else {
        (-1, name.strip_prefix("subtract")?)
    };
    if matches!(unit, "Milliseconds" | "Microseconds") {
        let (precision, micros) = match unit {
            "Milliseconds" => (MILLISECOND_DIGITS, 1000 * sign),
            _ => (6, sign),
        };
        return Some(Emitted::typed(
            format!(
                "make_timestamp(epoch_us({}) + CAST({} AS BIGINT) * ({micros}))",
                value.sql, count.sql
            ),
            ClickHouseType::DateTime64 { precision },
            value.nullable || count.nullable,
        ));
    }
    let ticks = if matches!(unit, "Months" | "Quarters" | "Years") {
        let months = sign
            * match unit {
                "Years" => 12,
                "Quarters" => 3,
                _ => 1,
            };
        let shifted = format!(
            "({} + to_months(CAST({} AS INTEGER) * ({months})))",
            value.sql, count.sql
        );
        let error = raise(
            "calendar shift beyond 2299",
            &ClickHouseType::integer(true, 64),
        );
        format!(
            "CASE WHEN year({shifted}) > 2299 THEN {error} WHEN {shifted} < TIMESTAMP '1970-01-01' THEN 0 ELSE CAST(epoch({shifted}) AS BIGINT) END"
        )
    } else {
        let seconds = sign
            * match unit {
                "Seconds" => 1,
                "Minutes" => 60,
                "Hours" => 3600,
                "Days" => 86400,
                "Weeks" => 604800,
                _ => return None,
            };
        format!(
            "CAST(epoch({}) AS BIGINT) + CAST({} AS BIGINT) * ({seconds})",
            value.sql, count.sql
        )
    };
    Some(Emitted::typed(
        format!("make_timestamp((({ticks}) & 4294967295) * 1000000)"),
        ClickHouseType::DateTime,
        value.nullable || count.nullable,
    ))
}

/// UTC calendar operations, excluding millisecond truncation of finer ticks because negative values round differently.
fn calendar(name: &str, value: &Emitted) -> Option<Emitted> {
    if value.data_type == ClickHouseType::integer(false, 32)
        && matches!(
            name,
            "fromUnixTimestamp" | "FROM_UNIXTIME" | "fromUnixTimestampInJodaSyntax"
        )
    {
        return Some(Emitted::typed(
            format!("make_timestamp(CAST({} AS BIGINT) * 1000000)", value.sql),
            ClickHouseType::DateTime,
            value.nullable,
        ));
    }
    if let ClickHouseType::DateTime64 { precision } = value.data_type {
        let x = &value.sql;
        let (sql, target) = match name {
            "toMillisecond" | "MILLISECOND" => (
                format!("CAST(millisecond({x}) % 1000 AS USMALLINT)"),
                ClickHouseType::integer(false, 16),
            ),
            "toStartOfSecond" => (
                format!("date_trunc('second', {x})"),
                value.data_type.clone(),
            ),
            "toStartOfMicrosecond" => (x.clone(), ClickHouseType::DateTime64 { precision: 6 }),
            "toStartOfMillisecond" if precision <= MILLISECOND_DIGITS => (
                x.clone(),
                ClickHouseType::DateTime64 {
                    precision: MILLISECOND_DIGITS,
                },
            ),
            _ => return None,
        };
        return Some(Emitted::typed(sql, target, value.nullable));
    }
    if value.data_type != ClickHouseType::DateTime {
        return None;
    }
    let x = &value.sql;
    let uint = |bits| ClickHouseType::integer(false, bits);
    let date = ClickHouseType::Date;
    let timestamp = ClickHouseType::DateTime;
    let week_start = |sql: String| {
        format!(
            "CASE WHEN {x} IS NOT NULL THEN greatest(DATE '1970-01-01', CAST({sql} AS DATE)) END"
        )
    };
    let (sql, target) = match name {
        "toYear" | "YEAR" | "toRelativeYearNum" => (format!("year({x})"), uint(16)),
        "toRelativeQuarterNum" => (format!("year({x}) * 4 + quarter({x}) - 1"), uint(32)),
        "toRelativeMonthNum" => (format!("year({x}) * 12 + month({x})"), uint(32)),
        "toRelativeWeekNum" => (
            format!("date_diff('day', DATE '1969-12-29', {x}) // 7"),
            uint(32),
        ),
        "toRelativeDayNum" => (
            format!("date_diff('day', DATE '1970-01-01', {x})"),
            uint(32),
        ),
        "toRelativeHourNum" => (
            format!("date_diff('hour', DATE '1970-01-01', {x})"),
            uint(32),
        ),
        "toRelativeMinuteNum" => (
            format!("date_diff('minute', DATE '1970-01-01', {x})"),
            uint(32),
        ),
        "toQuarter" | "QUARTER" => (format!("quarter({x})"), uint(8)),
        "toMonth" | "MONTH" => (format!("month({x})"), uint(8)),
        "monthName" => (format!("monthname({x})"), ClickHouseType::String),
        "toDayOfMonth" | "DAY" | "DAYOFMONTH" => (format!("day({x})"), uint(8)),
        "toDayOfYear" | "DAYOFYEAR" => (format!("dayofyear({x})"), uint(16)),
        "toDayOfWeek" | "DAYOFWEEK" => (format!("isodow({x})"), uint(8)),
        "toISOWeek" => (format!("week({x})"), uint(8)),
        "toISOYear" => (format!("isoyear({x})"), uint(16)),
        "toWeek" | "WEEK" => (format!("strftime({x}, '%U')"), uint(8)),
        "toYearWeek" | "YEARWEEK" => (
            format!("strftime(CAST({x} AS DATE) - CAST(dayofweek({x}) AS INTEGER), '%Y%U')"),
            uint(32),
        ),
        "toYearNumSinceEpoch" => (format!("year({x}) - 1970"), uint(16)),
        "toMonthNumSinceEpoch" => (
            format!("date_diff('month', DATE '1970-01-01', {x})"),
            uint(32),
        ),
        "timeZoneOffset" => (
            format!("CASE WHEN {x} IS NOT NULL THEN 0 END"),
            ClickHouseType::integer(true, 32),
        ),
        "timeSlot" => (
            format!("time_bucket(INTERVAL '30 minutes', {x})"),
            timestamp,
        ),
        "toHour" | "HOUR" => (format!("hour({x})"), uint(8)),
        "toMinute" | "MINUTE" => (format!("minute({x})"), uint(8)),
        "toSecond" | "SECOND" => (format!("second({x})"), uint(8)),
        "toYYYYMM" => (format!("strftime({x}, '%Y%m')"), uint(32)),
        "toYYYYMMDD" => (format!("strftime({x}, '%Y%m%d')"), uint(32)),
        "toYYYYMMDDhhmmss" => (format!("strftime({x}, '%Y%m%d%H%M%S')"), uint(64)),
        "toDaysSinceYearZero" | "TO_DAYS" => (
            format!("date_diff('day', DATE '0000-01-01', {x})"),
            uint(32),
        ),
        "toUnixTimestamp" | "toRelativeSecondNum" => (format!("epoch({x})"), uint(32)),
        "toStartOfDay" => (format!("date_trunc('day', {x})"), timestamp),
        "toStartOfHour" => (format!("date_trunc('hour', {x})"), timestamp),
        "toStartOfMinute" => (format!("date_trunc('minute', {x})"), timestamp),
        "toStartOfFiveMinute" | "toStartOfFiveMinutes" => {
            (format!("time_bucket(INTERVAL '5 minutes', {x})"), timestamp)
        }
        "toStartOfTenMinutes" => (
            format!("time_bucket(INTERVAL '10 minutes', {x})"),
            timestamp,
        ),
        "toStartOfFifteenMinutes" => (
            format!("time_bucket(INTERVAL '15 minutes', {x})"),
            timestamp,
        ),
        "toMonday" => (week_start(format!("date_trunc('week', {x})")), date),
        "toStartOfWeek" => (
            week_start(format!(
                "CAST({x} AS DATE) - CAST(dayofweek({x}) AS INTEGER)"
            )),
            date,
        ),
        "toStartOfISOYear" => (week_start(format!("date_trunc('isoyear', {x})")), date),
        "toStartOfMonth" => (format!("date_trunc('month', {x})"), date),
        "toStartOfQuarter" => (format!("date_trunc('quarter', {x})"), date),
        "toStartOfYear" => (format!("date_trunc('year', {x})"), date),
        "toLastDayOfMonth" | "LAST_DAY" => (format!("last_day({x})"), date),
        "toLastDayOfWeek" => (
            format!("CAST({x} AS DATE) + CAST(6 - dayofweek({x}) AS INTEGER)"),
            date,
        ),
        _ => return None,
    };
    Some(Emitted::typed(
        format!("CAST({sql} AS {})", target.duckdb_name()),
        target,
        value.nullable,
    ))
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
        &target,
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
