//! UTC calendar operations and DuckDB's separate month, day and microsecond fields.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::buckets::{bucket, timezone};
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, cast_type, expression, string_literal, typed_text,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::interval_fields::checked_interval;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::{target_type, uuid_text};
use crate::duckdb::conversion::_helpers::expressions::date_functions::{
    EPOCH_MICROS_RANGE, parsed_stamp,
};
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_text;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    days_in_month, naive_instant, time_micros, unit_type, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, outside, understood};
use crate::duckdb::conversion::constants::{
    DOUBLE_ZERO, MAX_YEAR, MICROS_PER_DAY, MICROS_PER_HOUR, MICROS_PER_MILLISECOND,
    MICROS_PER_MINUTE, MICROS_PER_SECOND, NANOSECOND_DIGITS, TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::DatabricksInput as Input;
use crate::duckdb::conversion::models::{DuckdbType, Span};

type Scalar = (String, DuckdbType);

fn unit(node: &Value) -> Result<String, Refusal> {
    let literal = understood(&node["literal"], "literal", &["literal_type", "value"])?;
    match (
        field(literal, "literal_type").as_str(),
        field(literal, "value").as_str(),
    ) {
        (Some("string"), Some(text)) => Ok(text.to_ascii_lowercase()),
        _ => Err(outside("date_part", "expected a literal unit".to_owned())),
    }
}

pub(super) fn infinite_literal(node: &Value) -> Result<Option<DuckdbType>, Refusal> {
    let value = node.get("cast").map_or(node, |cast| &cast["this"]);
    if !value["literal"]["value"]
        .as_str()
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "infinity" | "-infinity"))
    {
        return Ok(None);
    }
    let Some(cast) = node.get("cast") else {
        let fields = understood(&node["literal"], "literal", &["literal_type", "value"])?;
        return Ok(match field(fields, "literal_type").as_str() {
            Some("date") => Some(DuckdbType::Date),
            Some("timestamp") => Some(DuckdbType::Timestamp),
            _ => None,
        });
    };
    let fields = understood(cast, "cast", &["this", "to"])?;
    unit(value)?;
    let ty = target_type(field(fields, "to"))?;
    Ok(matches!(
        ty,
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
    )
    .then_some(ty))
}

fn infinity(node: &Value, input: &Input) -> Result<Option<DuckdbType>, Refusal> {
    if let Some(payload) = node.get("column") {
        let (name, ty) = bound_column(payload, input)?;
        return Ok(input.infinite.contains(&name).then_some(ty));
    }
    infinite_literal(node)
}

/// Only use where DuckDB returns NULL for both signs of infinity.
fn nullable(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Scalar, Refusal> {
    if let Some(ty) = infinity(node, input)? {
        return Ok((format!("CAST(NULL AS {})", cast_type(ty, ty)?), ty));
    }
    expression(node, input, log)
}

pub(super) fn interval_sql(span: Span) -> String {
    format!("ARRAY({}L, {}L, {}L)", span.months, span.days, span.micros)
}

/// Only the final projection uses native TIME. Intermediate expressions count microseconds.
pub(super) fn time_result(node: &Value, input: &Input, log: &ProvenanceLog) -> Option<String> {
    let valid = |text: &str| time_micros(text).is_some_and(|us| us < MICROS_PER_DAY);
    let times = |key: &str| {
        let (_, values) = input.text_values.iter().find(|(name, _)| name == key)?;
        values.iter().all(|s| valid(s)).then_some(())
    };
    if let Some(cast) = node.get("cast") {
        let Ok(fields) = understood(cast, "cast", &["this", "to"]) else {
            return None;
        };
        if !matches!(target_type(field(fields, "to")), Ok(DuckdbType::Time)) {
            return None;
        }
        let source = field(fields, "this");
        let sql = if source.get("null").is_some() {
            "NULL".to_owned()
        } else if let Ok(text) = literal(source) {
            valid(text).then(|| string_literal(text))?
        } else {
            let Ok((key, DuckdbType::Varchar)) = bound_column(&source["column"], input) else {
                return None;
            };
            times(&key)?;
            format!("`{key}`")
        };
        return Some(format!("CAST({sql} AS TIME(6))"));
    }
    if matches!(node["literal"]["literal_type"].as_str(), Some("time")) {
        let text = node["literal"]["value"].as_str()?;
        return valid(text).then(|| format!("CAST('{text}' AS TIME(6))"));
    }
    let micros = if node["function"]["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("make_time"))
    {
        let Ok((sql, DuckdbType::Time)) = expression(node, input, log) else {
            return None;
        };
        sql
    } else {
        let (op, pair) = node
            .get("add")
            .map(|p| ("+", p))
            .or_else(|| node.get("sub").map(|p| ("-", p)))?;
        let Ok(fields) = understood(pair, "time shift", &["left", "right"]) else {
            return None;
        };
        let Ok((clock, DuckdbType::Time)) = bound_column(&field(fields, "left")["column"], input)
        else {
            return None;
        };
        let Ok((span, DuckdbType::Interval)) =
            bound_column(&field(fields, "right")["column"], input)
        else {
            return None;
        };
        format!("PMOD(`{clock}` {op} (`{span}`[2] % {MICROS_PER_DAY}L), {MICROS_PER_DAY}L)")
    };
    Some(format!("CAST(TIMESTAMP_MICROS({micros}) AS TIME(6))"))
}

/// Compute the last day without constructing the first timestamp of the next year.
pub(super) fn period_end(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let Some(cast) = node.get("cast") else {
        return Ok(None);
    };
    let Some(add) = cast["this"].get("add") else {
        return Ok(None);
    };
    let Ok((op, [part, date])) = scalar(&add["left"]["function"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "date_trunc" | "datetrunc")
        || target_type(&cast["to"])? != DuckdbType::Date
        || add["right"].get("interval").is_none()
    {
        return Ok(None);
    }
    understood(cast, "cast", &["this", "to"])?;
    understood(add, "add", &["left", "right"])?;
    let _rule = log.rule(TEMPORAL_RULE);
    let span = interval_span(&add["right"]["interval"])?;
    let (sql, DuckdbType::Date) = expression(date, input, log)? else {
        return Ok(None);
    };
    let result = match (unit(part)?.as_str(), span.months, span.days, span.micros) {
        ("year", 12, 0, 0) => format!("MAKE_DATE(YEAR({sql}), 12, 31)"),
        ("quarter", 3, 0, 0) => format!("LAST_DAY(ADD_MONTHS(TRUNC({sql}, 'QUARTER'), 2))"),
        ("month", 1, 0, 0) => format!("LAST_DAY({sql})"),
        ("week", 0, 7, 0) => {
            let Ok((key, _)) = bound_column(&date["column"], input) else {
                return Ok(None);
            };
            let Some((_, values)) = input.text_values.iter().find(|(name, _)| *name == key) else {
                return Ok(None);
            };
            let last_year = MAX_YEAR.to_string();
            if values.iter().any(|s| s.starts_with(&last_year)) {
                return Ok(None);
            }
            format!("DATE_ADD(TRUNC({sql}, 'WEEK'), 6)")
        }
        _ => return Ok(None),
    };
    Ok(Some((result, DuckdbType::Date)))
}

/// The result transport drops the era. Bound every intermediate shift before emitting SQL.
pub(super) fn calendar_operator(
    kind: &str,
    left: &Scalar,
    right: &Scalar,
    input: &Input,
) -> Option<Scalar> {
    use DuckdbType::{Date, Interval, Time, Timestamp, TimestampTz};
    let (x, ty) = left;
    let (amount, unit) = right;
    let values = |sql: &str| {
        input
            .text_values
            .iter()
            .find(|(key, _)| format!("`{key}`") == sql)
            .map(|(_, values)| values)
    };
    let subtract = matches!(kind, "sub");
    let day = i128::from(MICROS_PER_DAY);
    let (mut backward, mut forward) = (0, 0);
    let direction = if subtract { -1 } else { 1 };
    let result = match (*ty, *unit) {
        (Date | Timestamp | TimestampTz, Interval) => {
            const MAX_MONTH_DAYS: i128 = 31;
            for value in values(amount)? {
                let span = interval_text(value)?;
                let fields = [
                    direction * i128::from(span.months) * MAX_MONTH_DAYS * day,
                    direction * i128::from(span.days) * day,
                    direction * i128::from(span.micros),
                ];
                backward = backward.min(fields.iter().copied().filter(|n| *n < 0).sum());
                forward = forward.max(fields.iter().copied().filter(|n| *n > 0).sum());
            }
            shift_calendar(x, *ty, amount, subtract)
        }
        (Date, DuckdbType::INTEGER) => {
            let (_, offsets) = input
                .numeric_values
                .iter()
                .find(|(key, _)| format!("`{key}`") == *amount)?;
            for offset in offsets.iter().flatten() {
                let shift = direction * (*offset as i128) * day;
                backward = backward.min(shift);
                forward = forward.max(shift);
            }
            let op = if subtract { "-" } else { "+" };
            (
                format!("DATE_FROM_UNIX_DATE(UNIX_DATE({x}) {op} {amount})"),
                Date,
            )
        }
        (Date, Time) if !subtract => {
            forward = day;
            (
                format!("CAST(TIMESTAMPADD(MICROSECOND, {amount}, {x}) AS TIMESTAMP_NTZ)"),
                Timestamp,
            )
        }
        _ => return None,
    };
    for value in values(x)? {
        let instant = i128::from(if *ty == TimestampTz {
            zoned_instant(value)?
        } else {
            naive_instant(value)?
        });
        if instant + backward < i128::from(EPOCH_MICROS_RANGE.0)
            || instant + forward > i128::from(EPOCH_MICROS_RANGE.1)
        {
            return None;
        }
    }
    Some(result)
}

/// Apply calendar fields before elapsed microseconds, also when subtracting.
fn shift_calendar(x: &str, ty: DuckdbType, span: &str, subtract: bool) -> Scalar {
    let sign = if subtract { "-" } else { "" };
    let sum = format!(
        "TIMESTAMPADD(MICROSECOND, {sign}{span}[2], TIMESTAMPADD(DAY, {sign}{span}[1], TIMESTAMPADD(MONTH, {sign}{span}[0], {x})))"
    );
    if ty == DuckdbType::TimestampTz {
        (sum, ty)
    } else {
        (
            format!("CAST({sum} AS TIMESTAMP_NTZ)"),
            DuckdbType::Timestamp,
        )
    }
}

pub(super) fn interval(payload: &Value) -> Result<Scalar, Refusal> {
    Ok((interval_sql(interval_span(payload)?), DuckdbType::Interval))
}

pub(super) fn interval_span(payload: &Value) -> Result<Span, Refusal> {
    let fields = understood(payload, "interval", &["this", "unit"])?;
    let literal = understood(
        &field(fields, "this")["literal"],
        "literal",
        &["literal_type", "value"],
    )?;
    let mut text = field(literal, "value")
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let suffix = field(fields, "unit");
    if !suffix.is_null() {
        let suffix = understood(suffix, "unit", &["type", "unit", "use_plural"])?;
        let word = field(suffix, "unit").as_str().unwrap_or_default();
        if !text.bytes().all(|b| b.is_ascii_digit()) || word.is_empty() {
            return Err(outside(
                "interval",
                "expected a whole interval amount".to_owned(),
            ));
        }
        text = format!("{text} {word}");
    }
    checked_interval(&text)
        .ok_or_else(|| outside("interval", "unsupported interval literal".to_owned()))
}

pub(super) fn extract(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(TEMPORAL_RULE);
    let fields = understood(payload, "extract", &["field", "this"])?;
    let key = field(fields, "field");
    let name = key
        .as_str()
        .or_else(|| key["Custom"].as_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    date_part(&name, nullable(field(fields, "this"), input, log)?)
}

fn date_part(name: &str, value: Scalar) -> Result<Scalar, Refusal> {
    if matches!(
        name,
        "epoch_ms"
            | "epoch_us"
            | "epoch_ns"
            | "last_day"
            | "days_in_month"
            | "dayname"
            | "monthname"
    ) {
        return Err(outside("date_part", format!("unsupported unit {name}")));
    }
    part(name, value)
}

/// A carried minute is representable, but TIME cannot retain DuckDB's 24:00:00.
fn clock_seconds(hour: f64, minute: f64, seconds: f64) -> bool {
    if !(0.0..=60.0).contains(&seconds) {
        return false;
    }
    let micros = seconds * MICROS_PER_SECOND as f64;
    let whole = micros.fract() == DOUBLE_ZERO;
    let half = (0.0..1.0).contains(&seconds)
        && matches!(micros.fract(), 0.5)
        && seconds.to_string() == format!("{seconds:.7}");
    (whole || half)
        && (hour as i64 * MICROS_PER_HOUR
            + minute as i64 * MICROS_PER_MINUTE
            + micros.round() as i64)
            < MICROS_PER_DAY
}

/// Check the input rows before narrowing BIGINT calendar fields to INT or seconds to DECIMAL.
fn construct(name: &str, args: &[Value], input: &Input) -> Result<Scalar, Refusal> {
    use DuckdbType::{Date, Double, Signed, Time, Timestamp, TimestampTz};
    let invalid = || {
        outside(
            name,
            "expected known in-range calendar fields and whole microseconds".to_owned(),
        )
    };
    const ZERO: f64 = 0.0;
    const MODERN_YEARS: std::ops::RangeInclusive<f64> = 1970.0..=9998.0;
    let (args, zone) = match (name, args) {
        ("make_timestamptz", [fields @ .., zone]) if matches!(fields, [_, _, _, _, _, _]) => {
            let zone = literal(zone)?;
            if !matches!(zone, "UTC" | "America/New_York" | "Asia/Kolkata") {
                return Err(invalid());
            }
            (fields, zone)
        }
        _ => (args, "UTC"),
    };
    let mut columns: Vec<&[Option<f64>]> = Vec::new();
    let mut sql: Vec<String> = Vec::new();
    for arg in args {
        let (key, ty) = bound_column(&arg["column"], input)?;
        let (_, values) = input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)?;
        columns.push(values);
        sql.push(match ty {
            Signed { .. } => {
                if matches!(name, "make_time") && values.iter().flatten().any(|v| v.fract() != ZERO)
                {
                    return Err(invalid());
                }
                format!("CAST(`{key}` AS INT)")
            }
            Double if columns.len() == args.len() && !matches!(name, "make_date") => {
                format!("CAST(`{key}` AS DECIMAL(8,6))")
            }
            _ => return Err(invalid()),
        });
    }
    for (row, _) in columns[0].iter().enumerate() {
        let field = |i: usize| columns[i][row].unwrap_or(1.0);
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&field(0)) {
            if columns.iter().any(|values| values[row].is_none()) {
                return Err(invalid());
            }
            continue;
        }
        if !matches!(zone, "UTC")
            && columns.iter().all(|values| values[row].is_some())
            && (!MODERN_YEARS.contains(&field(0))
                || matches!(zone, "America/New_York") && (1.0..3.0).contains(&field(3)))
        {
            return Err(invalid());
        }
        let offset = if matches!(name, "make_time") {
            0
        } else {
            if !(1.0..=f64::from(MAX_YEAR)).contains(&field(0)) || !(1.0..=12.0).contains(&field(1))
            {
                return Err(invalid());
            }
            let days = days_in_month(field(0) as i32, field(1) as u32);
            if !(1.0..=f64::from(days)).contains(&field(2)) {
                return Err(invalid());
            }
            3
        };
        if !matches!(name, "make_date") {
            let seconds = field(offset + 2);
            let hour = field(offset);
            let minute = field(offset + 1);
            if !(0.0..24.0).contains(&hour) || !(0.0..60.0).contains(&minute) {
                return Err(invalid());
            }
            let valid = if matches!(name, "make_time") {
                clock_seconds(hour, minute, seconds)
            } else {
                (0.0..60.0).contains(&seconds) && (seconds * 1e6).fract() == ZERO
            };
            if !valid {
                return Err(invalid());
            }
        }
    }
    let fields = sql.join(", ");
    Ok(match name {
        "make_date" => (format!("MAKE_DATE({fields})"), Date),
        "make_time" => (
            format!(
                "({} * 3600000000L + {} * 60000000L + CAST({} * 1000000 AS BIGINT))",
                sql[0], sql[1], sql[2]
            ),
            Time,
        ),
        "make_timestamp" => (format!("MAKE_TIMESTAMP_NTZ({fields})"), Timestamp),
        _ => (format!("MAKE_TIMESTAMP({fields}, '{zone}')"), TimestampTz),
    })
}

/// Only fold values known to parse, or known to fail every supplied format.
fn parse_time(name: &str, arg: &Value, pattern: &Value, input: &Input) -> Result<Scalar, Refusal> {
    let invalid = || {
        outside(
            name,
            "expected a known timestamp and supported formats".to_owned(),
        )
    };
    let formats = if let Some(array) = pattern.get("array") {
        let fields = understood(array, "array", &["expressions"])?;
        field(fields, "expressions")
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(literal)
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![literal(pattern)?]
    };
    let ty = match formats.as_slice() {
        ["%Y-%m-%d %H:%M:%S%z"] => DuckdbType::TimestampTz,
        ["%Y-%m-%d %H:%M:%S"] => DuckdbType::Timestamp,
        [_, ..]
            if formats
                .iter()
                .all(|f| matches!(*f, "%Y-%m-%d" | "%d/%m/%Y")) =>
        {
            DuckdbType::Timestamp
        }
        _ => return Err(invalid()),
    };
    let target = cast_type(ty, ty)?;
    let null = format!("CAST(NULL AS {target})");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let parse = |text: &str| {
        let value = text.trim_matches(' ');
        for format in &formats {
            let mut normalized = value.to_owned();
            if matches!(*format, "%Y-%m-%d")
                && let [year, month, day] = value.split('-').collect::<Vec<_>>().as_slice()
                && digits(month)
                && digits(day)
            {
                normalized = format!("{year}-{month:0>2}-{day:0>2}");
            }
            if let Some(stamp) = parsed_stamp(&normalized, format) {
                if let Some(stamp) = stamp {
                    return typed_text(&stamp, ty).ok_or_else(invalid);
                }
                if matches!(name, "try_strptime") {
                    return Ok(null.clone());
                }
                return Err(invalid());
            }
        }
        if value.bytes().any(|b| b.is_ascii_digit())
            || matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "epoch" | "infinity" | "-infinity"
            )
        {
            return Err(invalid());
        }
        if matches!(name, "try_strptime") {
            return Ok(null.clone());
        }
        let attempts = formats
            .iter()
            .map(|format| {
                let pattern = match *format {
                    "%Y-%m-%d %H:%M:%S%z" => "yyyy-MM-dd HH:mm:ssXX",
                    "%Y-%m-%d %H:%M:%S" => "yyyy-MM-dd HH:mm:ss",
                    "%d/%m/%Y" => "dd/MM/yyyy",
                    _ => "yyyy-MM-dd",
                };
                format!("TRY_TO_TIMESTAMP({}, '{pattern}')", string_literal(text))
            })
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!(
            "CAST(ELEMENT_AT(ARRAY_COMPACT(ARRAY({attempts})), 1) AS {target})"
        ))
    };
    let Some(col) = arg.get("column") else {
        return Ok((parse(literal(arg)?)?, ty));
    };
    let (key, source) = bound_column(col, input)?;
    if source != DuckdbType::Varchar {
        return Err(invalid());
    }
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    if values.is_empty() {
        return Ok((null, ty));
    }
    let mut sql = format!("CASE `{key}`");
    for value in values {
        sql.push_str(&format!(
            " WHEN {} THEN {}",
            string_literal(value),
            parse(value)?
        ));
    }
    Ok((format!("{sql} ELSE {null} END"), ty))
}

/// Removing the offset before parsing preserves local fields rather than converting to UTC.
fn local_clock(source: &Value, input: &Input) -> Option<String> {
    if let Ok(stamp) = literal(source) {
        naive_instant(stamp)?.checked_mul(1_000)?;
        return typed_text(stamp, DuckdbType::Timestamp);
    }
    let Ok((op, [arg, pattern, replacement])) = scalar(&source["function"]) else {
        return None;
    };
    if !matches!(
        (op.as_str(), literal(pattern), literal(replacement)),
        ("regexp_replace", Ok(" [+-][0-9:]+$"), Ok(""))
    ) {
        return None;
    }
    let Ok((key, DuckdbType::Varchar)) = bound_column(&arg["column"], input) else {
        return None;
    };
    let (_, values) = input.text_values.iter().find(|(name, _)| *name == key)?;
    for value in values {
        let (stamp, offset) = value.rsplit_once(' ')?;
        let digits = offset.strip_prefix(['+', '-'])?;
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit() || b == b':')
            || stamp
                .split_once([' ', 'T'])
                .is_some_and(|(_, clock)| clock.starts_with("24:"))
        {
            return None;
        }
        naive_instant(stamp)?.checked_mul(1_000)?;
    }
    Some(format!(
        "CAST(REGEXP_REPLACE(`{key}`, ' [+-][0-9:]+$', '') AS TIMESTAMP_NTZ)"
    ))
}

/// Preserve the written offset and local fields independently, including signed zero.
pub(super) fn offset_text(node: &Value, input: &Input) -> Option<String> {
    let clock = &node["concat"]["left"]["concat"]["left"];
    let Ok((_, [stamp, _])) = scalar(&clock["function"]) else {
        return None;
    };
    let local = &stamp["cast"]["this"];
    let Ok((_, [arg, _, _])) = scalar(&local["function"]) else {
        return None;
    };
    let Ok((key, _)) = bound_column(&arg["column"], input) else {
        return None;
    };
    let Ok(source) = qualified(&arg["column"]) else {
        return None;
    };
    let wall = local_clock(local, input)?;
    let (_, values) = input.text_values.iter().find(|(name, _)| *name == key)?;
    for value in values {
        let [_, _, offset] = value.split(' ').collect::<Vec<_>>()[..] else {
            return None;
        };
        if !matches!(
            offset.as_bytes(),
            [
                b'+' | b'-',
                b'0'..=b'9',
                b'0'..=b'9',
                b':',
                b'0'..=b'9',
                b'0'..=b'9'
            ]
        ) {
            return None;
        }
    }
    let expected = format!(
        "strftime(CAST(regexp_replace({source}, ' [+-][0-9:]+$', '') AS TIMESTAMP_NS), '%Y-%m-%d %H:%M:%S.%n') || ' ' || list_transform([replace(split_part({source}, ' ', 3), ':', '')], lambda tz: CASE WHEN tz IN ('+0000','-0000') THEN 'Z' ELSE left(tz, 3) || ':' || right(tz, 2) END)[1]"
    );
    matches!(matches_formula(node, &expected), Ok(true)).then(|| format!(
        "CONCAT(DATE_FORMAT({wall}, 'yyyy-MM-dd HH:mm:ss.SSSSSSSSS'), ' ', CASE WHEN RIGHT(`{key}`, 6) IN ('+00:00', '-00:00') THEN 'Z' ELSE RIGHT(`{key}`, 6) END)"
    ))
}

/// A microsecond timestamp has zero nanosecond remainder, including before 1970.
fn floored_epoch(arg: &Value, input: &Input) -> Option<Scalar> {
    const NANOS_PER_MICRO: i64 = 1_000;
    let diff = &arg["paren"]["this"]["sub"];
    let div = &diff["left"]["operator"];
    let case = &diff["right"]["paren"]["this"]["case"];
    let [pair] = case["whens"].as_array()?.as_slice() else {
        return None;
    };
    let check = &pair[0]["lt"];
    let rem = &check["left"]["mod"];
    if !matches!(div["operator"]["var"]["this"].as_str(), Some("//"))
        || integer(&div["expression"])? != NANOS_PER_MICRO
        || !case["operand"].is_null()
        || integer(&rem["right"])? != NANOS_PER_MICRO
        || integer(&check["right"])? != 0
        || integer(&pair[1])? != 1
        || integer(&case["else_"])? != 0
    {
        return None;
    }
    let epoch = |node: &Value| {
        let Ok((op, [value])) = scalar(&node["function"]) else {
            return None;
        };
        if !matches!(op.as_str(), "epoch_ns") {
            return None;
        }
        if let Some(cast) = value.get("cast") {
            let Ok(fields) = understood(cast, "cast", &["this", "to"]) else {
                return None;
            };
            if unit_type(field(fields, "to")) == Some((DuckdbType::Timestamp, NANOSECOND_DIGITS)) {
                let Ok(_) = understood(
                    field(fields, "to"),
                    "type",
                    &["data_type", "name", "spelling"],
                ) else {
                    return None;
                };
                return local_clock(field(fields, "this"), input);
            }
            let Ok(DuckdbType::Timestamp) = target_type(field(fields, "to")) else {
                return None;
            };
            let Ok(text) = literal(field(fields, "this")) else {
                return None;
            };
            naive_instant(text)?.checked_mul(NANOS_PER_MICRO)?;
            return typed_text(text, DuckdbType::Timestamp);
        }
        let Ok((key, DuckdbType::Timestamp)) = bound_column(&value["column"], input) else {
            return None;
        };
        (!input.infinite.contains(&key)).then(|| format!("`{key}`"))
    };
    let stamp = epoch(&div["this"])?;
    if stamp != epoch(&rem["left"])? {
        return None;
    }
    Some((
        format!(
            "CAST(TIMESTAMP_MICROS((UNIX_MICROS(CAST({stamp} AS TIMESTAMP)) * 1000L) DIV 1000L) AS TIMESTAMP_NTZ)"
        ),
        DuckdbType::Timestamp,
    ))
}

/// Keep exact microseconds or let checked BIGINT arithmetic and casts reproduce overflow.
fn epoch_stamp(name: &str, arg: &Value, input: &Input) -> Result<Scalar, Refusal> {
    const ZERO: f64 = 0.0;
    const EXACT_MICROS: f64 = 9_007_199_254_740_991.0;
    let invalid = || outside(name, "expected an exact finite epoch column".to_owned());
    if matches!(name, "make_timestamp")
        && let Some(result) = floored_epoch(arg, input)
    {
        return Ok(result);
    }
    let (key, ty) = bound_column(&arg["column"], input)?;
    let (_, values) = input
        .numeric_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    let scale = match (name, ty) {
        ("to_timestamp", DuckdbType::Double) => MICROS_PER_SECOND,
        ("make_timestamp_ms", DuckdbType::Signed { .. }) => MICROS_PER_MILLISECOND,
        ("make_timestamp" | "make_timestamptz", DuckdbType::Signed { .. }) => 1,
        _ => return Err(invalid()),
    };
    for value in values.iter().flatten() {
        if scale == MICROS_PER_MILLISECOND
            && value.abs() > (i64::MAX / MICROS_PER_MILLISECOND) as f64
            || ty == DuckdbType::Double && !value.is_finite()
        {
            continue;
        }
        let micros = *value * scale as f64;
        if !(-EXACT_MICROS..=EXACT_MICROS).contains(&micros) || micros.fract() != ZERO {
            return Err(invalid());
        }
    }
    let sql = format!("TIMESTAMP_MICROS(CAST(`{key}` * {scale}L AS BIGINT))");
    if matches!(name, "make_timestamptz" | "to_timestamp") {
        Ok((sql, DuckdbType::TimestampTz))
    } else {
        Ok((
            format!("CAST({sql} AS TIMESTAMP_NTZ)"),
            DuckdbType::Timestamp,
        ))
    }
}

fn calendar_text(
    arg: &Value,
    pattern: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    use DuckdbType::{Date, Timestamp, TimestampTz, Varchar};
    let invalid = || outside("strftime", "unsupported date format".to_owned());
    let (value, ty) = if let Ok((make, [epoch])) = scalar(&arg["function"])
        && matches!(make.as_str(), "make_timestamp_ns")
        && let Ok((unit, [clock])) = scalar(&epoch["function"])
        && matches!(unit.as_str(), "epoch_ns")
    {
        let (sql, DuckdbType::Time) = expression(clock, input, log)? else {
            return Err(invalid());
        };
        (format!("TIMESTAMP_MICROS({sql})"), Timestamp)
    } else {
        nullable(arg, input, log)?
    };
    if !matches!(ty, Date | Timestamp | TimestampTz) {
        return Err(invalid());
    }
    let mut parts: Vec<String> = Vec::new();
    let mut format = String::new();
    let flush = |format: &mut String, parts: &mut Vec<String>| {
        if !format.is_empty() {
            parts.push(format!("DATE_FORMAT({value}, '{format}')"));
            format.clear();
        }
    };
    let mut chars = literal(pattern)?.chars();
    while let Some(ch) = chars.next() {
        if matches!(ch, ' ' | '-' | ':' | '.' | '/' | ',') {
            format.push(ch);
            continue;
        }
        if ch != '%' {
            flush(&mut format, &mut parts);
            parts.push(string_literal(&ch.to_string()));
            continue;
        }
        let spec = chars.next().ok_or_else(invalid)?;
        let field = match spec {
            'Y' => "yyyy",
            'y' => "yy",
            'm' => "MM",
            'd' => "dd",
            'H' => "HH",
            'I' => "hh",
            'M' => "mm",
            'S' => "ss",
            'f' => "SSSSSS",
            'n' => "SSSSSSSSS",
            'p' => "a",
            'a' => "EEE",
            'A' => "EEEE",
            'b' => "MMM",
            'B' => "MMMM",
            'j' => "DDD",
            _ => {
                flush(&mut format, &mut parts);
                parts.push(match spec {
                    'z' => "'+00'".to_owned(),
                    'Z' if ty == TimestampTz => "'UTC'".to_owned(),
                    'u' => format!("CAST(WEEKDAY({value}) + 1 AS STRING)"),
                    'w' => format!("CAST(DAYOFWEEK({value}) - 1 AS STRING)"),
                    'G' => format!("LPAD(CAST(YEAR(DATE_ADD(CAST({value} AS DATE), 3 - WEEKDAY({value}))) AS STRING), 4, '0')"),
                    'U' | 'W' => {
                        let weekday = if spec == 'U' { format!("DAYOFWEEK({value}) - 1") } else { format!("WEEKDAY({value})") };
                        format!("LPAD(CAST((DAYOFYEAR({value}) + 6 - ({weekday})) DIV 7 AS STRING), 2, '0')")
                    }
                    _ => return Err(invalid()),
                });
                continue;
            }
        };
        if format.ends_with(char::is_alphabetic) {
            flush(&mut format, &mut parts);
        }
        format.push_str(field);
    }
    if infinity(arg, input)?.is_some() {
        let sign = if let Some(key) = arg.get("column") {
            let (name, _) = bound_column(key, input)?;
            let (_, values) = input
                .text_values
                .iter()
                .find(|(k, _)| *k == name)
                .ok_or_else(invalid)?;
            let first = values.first().ok_or_else(invalid)?;
            if !values.iter().all(|s| s.eq_ignore_ascii_case(first)) {
                return Err(invalid());
            }
            first.to_ascii_lowercase()
        } else {
            arg.get("cast").map_or(arg, |cast| &cast["this"])["literal"]["value"]
                .as_str()
                .ok_or_else(invalid)?
                .to_ascii_lowercase()
        };
        return Ok((string_literal(&sign), Varchar));
    }
    if parts.is_empty() && !format.is_empty() {
        return Ok((format!("DATE_FORMAT({value}, '{format}')"), Varchar));
    }
    flush(&mut format, &mut parts);
    let text = if parts.is_empty() {
        "''".to_owned()
    } else {
        format!("CONCAT({})", parts.join(", "))
    };
    Ok((format!("IF({value} IS NULL, NULL, {text})"), Varchar))
}

fn uuid_stamp(arg: &Value, input: &Input) -> Result<Scalar, Refusal> {
    const LAST_MILLISECOND: u64 = 253_402_300_799_999;
    let invalid = || {
        outside(
            "uuid_extract_timestamp",
            "expected version 7 UUIDs with representable timestamps".to_owned(),
        )
    };
    let (key, DuckdbType::Uuid) = bound_column(arg.get("column").ok_or_else(invalid)?, input)?
    else {
        return Err(invalid());
    };
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    for value in values {
        let uuid = uuid_text(value).ok_or_else(invalid)?;
        let millis =
            u64::from_str_radix(&uuid[..13].replace('-', ""), 16).map_err(|_| invalid())?;
        if !uuid[14..].starts_with('7') || millis > LAST_MILLISECOND {
            return Err(invalid());
        }
    }
    Ok((
        format!(
            "TIMESTAMP_MILLIS(CAST(CONV(REPLACE(LEFT(`{key}`, 13), '-', ''), 16, 10) AS BIGINT))"
        ),
        DuckdbType::TimestampTz,
    ))
}

pub(super) fn temporal_call(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let read = |node| nullable(node, input, log);
    let result = match (name, args) {
        ("least" | "greatest", [a, b]) if !input.infinite.is_empty() => {
            let (Ok(left), Ok(right)) = (
                bound_column(&a["column"], input),
                bound_column(&b["column"], input),
            ) else {
                return Ok(None);
            };
            let ((bound, ty), (other, other_ty)) = if input.infinite.contains(&left.0) {
                (left, right)
            } else {
                (right, left)
            };
            if !input.infinite.contains(&bound) {
                return Ok(None);
            }
            let values = |key: &str| {
                input
                    .text_values
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v)
            };
            let sign = if matches!(name, "least") {
                "infinity"
            } else {
                "-infinity"
            };
            if ty != other_ty
                || input.infinite.contains(&other)
                || !matches!((values(&bound), values(&other)), (Some(bounds), Some(peers)) if bounds.len() == peers.len() && bounds.iter().all(|v| v.eq_ignore_ascii_case(sign)))
            {
                return Err(outside(
                    "column",
                    "Databricks cannot represent an infinite date or timestamp".to_owned(),
                ));
            }
            (format!("`{other}`"), ty)
        }
        ("uuid_extract_timestamp", [arg]) => uuid_stamp(arg, input)?,
        ("time_bucket", _) => bucket(args, input, log)?,
        ("make_timestamp" | "make_timestamp_ms" | "make_timestamptz" | "to_timestamp", [arg]) => {
            epoch_stamp(name, arg, input)?
        }
        ("timezone", [zone, arg]) => return timezone(zone, arg, input, log).map(Some),
        ("strptime" | "try_strptime", [arg, pattern]) => parse_time(name, arg, pattern, input)?,
        ("make_time" | "make_date", [_, _, _])
        | ("make_timestamptz", [_, _, _, _, _, _, _])
        | ("make_timestamp" | "make_timestamptz", [_, _, _, _, _, _]) => {
            construct(name, args, input)?
        }
        ("strftime", [arg, pattern]) => calendar_text(arg, pattern, input, log)?,
        ("isfinite" | "isinf", [x]) if infinity(x, input)?.is_some() => {
            (matches!(name, "isinf").to_string(), DuckdbType::Boolean)
        }
        ("date_part" | "datepart", [key, x]) => date_part(&unit(key)?, read(x)?)?,
        ("date_add", [x, span]) => {
            let (x, ty) = expression(x, input, log)?;
            let (span, duration) = expression(span, input, log)?;
            if duration != DuckdbType::Interval
                || !matches!(
                    ty,
                    DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
                )
            {
                return Err(outside(
                    "date_add",
                    "expected a date or timestamp and an interval".to_owned(),
                ));
            }
            shift_calendar(&x, ty, &span, false)
        }
        ("date_diff" | "datediff" | "date_sub" | "datesub", [key, a, b]) => difference(
            &unit(key)?,
            matches!(name, "date_sub" | "datesub"),
            read(a)?,
            read(b)?,
        )?,
        ("date_trunc" | "datetrunc", [key, x]) => {
            let key = unit(key)?;
            let (sql, ty) = expression(x, input, log)?;
            if !matches!(
                key.as_str(),
                "year"
                    | "quarter"
                    | "month"
                    | "week"
                    | "day"
                    | "hour"
                    | "minute"
                    | "second"
                    | "millisecond"
            ) || !matches!(
                ty,
                DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
            ) {
                return Err(outside(
                    "date_trunc",
                    "unsupported unit or temporal type".to_owned(),
                ));
            }
            let result = format!("DATE_TRUNC('{key}', {sql})");
            if ty == DuckdbType::TimestampTz {
                (result, ty)
            } else {
                (
                    format!("CAST({result} AS TIMESTAMP_NTZ)"),
                    DuckdbType::Timestamp,
                )
            }
        }
        (
            "year" | "month" | "day" | "dayofmonth" | "dayofyear" | "quarter" | "weekofyear"
            | "hour" | "minute" | "second" | "millisecond" | "microsecond" | "dayofweek" | "dow"
            | "weekday" | "isodow" | "week" | "last_day" | "days_in_month" | "epoch_us"
            | "epoch_ms" | "epoch_ns" | "epoch" | "isoyear" | "yearweek" | "century" | "millennium"
            | "decade" | "era" | "timezone" | "timezone_hour" | "timezone_minute" | "monthname"
            | "dayname" | "julian",
            [x],
        ) => part(name, read(x)?)?,
        _ => return Ok(None),
    };
    let _rule = log.rule(TEMPORAL_RULE);
    Ok(Some(result))
}

/// Render a DuckDB part for direct calls and calendar steps.
pub(super) fn part(name: &str, (sql, ty): Scalar) -> Result<Scalar, Refusal> {
    use DuckdbType::{Date, Double, Interval, Time, Timestamp, TimestampTz, Varchar};
    let invalid = || outside("extract", format!("unsupported {name} for {ty:?}"));
    let long = |body: String| (format!("CAST({body} AS BIGINT)"), DuckdbType::BIGINT);
    let micros = match ty {
        Time => sql.clone(),
        Interval => format!("{sql}[2]"),
        Date | Timestamp | TimestampTz => format!("UNIX_MICROS(CAST({sql} AS TIMESTAMP))"),
        _ => return Err(invalid()),
    };
    let minute = if matches!(ty, Time | Interval) {
        format!("({micros} % 60000000L)")
    } else {
        format!("PMOD({micros}, 60000000L)")
    };
    let result = match name {
        "microseconds" | "microsecond" => long(minute),
        "milliseconds" | "millisecond" => long(format!("{minute} DIV 1000L")),
        "seconds" | "second" => long(format!("{minute} DIV 1000000L")),
        "epoch" if ty == Interval => (
            format!(
                "((({sql}[0] DIV 12) * 31557600D + ({sql}[0] % 12) * 2592000D + {sql}[1] * 86400D) + {micros} / 1000000D)"
            ),
            Double,
        ),
        "epoch" => (format!("({micros} / 1000000D)"), Double),
        "epoch_us" if ty != Interval => (micros, DuckdbType::BIGINT),
        "epoch_ms" if matches!(ty, Timestamp | TimestampTz) => {
            long(format!("ROUND(CAST({micros} AS DECIMAL(20,0)) / 1000, 0)"))
        }
        "epoch_ms" if matches!(ty, Time | Date) => long(format!("{micros} DIV 1000L")),
        "epoch_ns" if ty != Interval => long(format!("{micros} * 1000L")),
        "hour" if matches!(ty, Time | Interval) => long(format!("{micros} DIV 3600000000L")),
        "minute" if matches!(ty, Time | Interval) => long(format!("({micros} DIV 60000000L) % 60")),
        "day" if ty == Interval => long(format!("{sql}[1]")),
        "month" if ty == Interval => long(format!("{sql}[0] % 12")),
        "year" if ty == Interval => long(format!("{sql}[0] DIV 12")),
        _ if matches!(ty, Time | Interval) => return Err(invalid()),
        "year" | "month" | "day" | "dayofmonth" | "dayofyear" | "quarter" | "weekofyear"
        | "hour" | "minute" => long(format!("{}({sql})", name.to_ascii_uppercase())),
        "doy" => long(format!("DAYOFYEAR({sql})")),
        "dayofweek" | "dow" | "weekday" => long(format!("DAYOFWEEK({sql}) - 1")),
        "isodow" => long(format!("WEEKDAY({sql}) + 1")),
        "week" => long(format!("WEEKOFYEAR({sql})")),
        "isoyear" => long(format!("EXTRACT(YEAROFWEEK FROM {sql})")),
        "yearweek" => long(format!(
            "EXTRACT(YEAROFWEEK FROM {sql}) * 100 + IF(EXTRACT(YEAROFWEEK FROM {sql}) > 0, 1, -1) * WEEKOFYEAR({sql})"
        )),
        "last_day" => (format!("LAST_DAY({sql})"), Date),
        "days_in_month" => long(format!("DAY(LAST_DAY({sql}))")),
        "dayname" => (format!("DATE_FORMAT({sql}, 'EEEE')"), Varchar),
        "monthname" => (format!("DATE_FORMAT({sql}, 'MMMM')"), Varchar),
        "decade" => long(format!("YEAR({sql}) DIV 10")),
        "century" | "millennium" => {
            let width = if matches!(name, "century") { 100 } else { 1000 };
            long(format!(
                "IF(YEAR({sql}) > 0, ((YEAR({sql}) - 1) DIV {width}) + 1, (YEAR({sql}) DIV {width}) - 1)"
            ))
        }
        "era" => long(format!("YEAR({sql}) > 0")),
        "timezone" | "timezone_hour" | "timezone_minute" => {
            long(format!("IF({sql} IS NULL, NULL, 0)"))
        }
        "julian" => (
            format!(
                "(DATEDIFF(CAST({sql} AS DATE), DATE '1970-01-01') + 2440588D + PMOD({micros}, 86400000000L) / 86400000000D)"
            ),
            Double,
        ),
        _ => return Err(invalid()),
    };
    Ok(result)
}

/// Render a whole interval or a boundary count for direct calls and shared steps.
pub(super) fn difference(
    unit: &str,
    whole: bool,
    (a, ty): Scalar,
    (b, other): Scalar,
) -> Result<Scalar, Refusal> {
    use DuckdbType::{Date, Time, Timestamp, TimestampTz};
    let invalid = || {
        outside(
            "date_diff",
            format!("unsupported {unit} difference for {ty:?} and {other:?}"),
        )
    };
    if ty != other || !matches!(ty, Date | Time | Timestamp | TimestampTz) {
        return Err(invalid());
    }
    let size = match unit {
        "microsecond" => Some(1),
        "millisecond" => Some(1000),
        "hour" => Some(MICROS_PER_HOUR),
        "minute" => Some(MICROS_PER_MINUTE),
        "second" => Some(MICROS_PER_SECOND),
        _ => None,
    };
    let body = if let Some(size) = size {
        let unscaled = |x: String| {
            if ty == Time {
                x
            } else {
                format!("UNIX_MICROS(CAST({x} AS TIMESTAMP))")
            }
        };
        let (x, y) = (unscaled(a), unscaled(b));
        if whole {
            format!("({y} - {x}) DIV {size}L")
        } else {
            let boundary = |v: &str| format!("(({v} - PMOD({v}, {size}L)) DIV {size}L)");
            format!("{} - {}", boundary(&y), boundary(&x))
        }
    } else {
        match unit {
            _ if ty == Time => return Err(invalid()),
            "day" if whole => format!("TIMESTAMPDIFF(DAY, {a}, {b})"),
            "day" => format!("DATEDIFF({b}, {a})"),
            "week" if whole => format!("TIMESTAMPDIFF(DAY, {a}, {b}) DIV 7"),
            "week" => format!("DATEDIFF({b}, {a}) DIV 7"),
            "month" | "quarter" | "year" if whole => {
                let divisor = match unit {
                    "month" => 1,
                    "quarter" => 3,
                    _ => 12,
                };
                let n = format!("((YEAR({b}) - YEAR({a})) * 12 + MONTH({b}) - MONTH({a}))");
                format!(
                    "({n} + CASE WHEN {a} <= {b} AND TIMESTAMPADD(MONTH, {n}, {a}) > {b} THEN -1 WHEN {a} > {b} AND TIMESTAMPADD(MONTH, -{n}, {b}) > {a} THEN 1 ELSE 0 END) DIV {divisor}"
                )
            }
            "quarter" => format!("(YEAR({b}) - YEAR({a})) * 4 + QUARTER({b}) - QUARTER({a})"),
            "month" | "year" if !whole => {
                let years = format!("(YEAR({b}) - YEAR({a}))");
                if matches!(unit, "month") {
                    format!("{years} * 12 + MONTH({b}) - MONTH({a})")
                } else {
                    years
                }
            }
            _ => return Err(invalid()),
        }
    };
    Ok((format!("CAST(({body}) AS BIGINT)"), DuckdbType::BIGINT))
}
