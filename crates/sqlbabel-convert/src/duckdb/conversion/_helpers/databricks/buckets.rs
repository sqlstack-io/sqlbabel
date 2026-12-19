//! Finite UTC buckets and zone changes on closed sets of inline rows.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    cast_type, column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::temporal::{interval_span, interval_sql};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_text;
use crate::duckdb::conversion::_helpers::expressions::temporal::{naive_instant, zoned_instant};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{MICROS_PER_DAY, TEMPORAL_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Span};

type Scalar = (String, DuckdbType);

fn known<'a>(node: &Value, input: &'a DatabricksInput) -> Result<&'a [String], Refusal> {
    let (key, _) = column(&node["column"], &input.columns)?;
    input
        .text_values
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, values)| values.as_slice())
        .ok_or_else(|| {
            outside(
                "temporal",
                "expected a column of known literal values".to_owned(),
            )
        })
}

fn bounded(
    node: &Value,
    ty: DuckdbType,
    input: &DatabricksInput,
    start: &str,
) -> Result<bool, Refusal> {
    let parse = if ty == DuckdbType::TimestampTz {
        zoned_instant
    } else {
        naive_instant
    };
    let range = naive_instant(start).zip(naive_instant("2100-01-01"));
    Ok(known(node, input)?
        .iter()
        .all(|s| matches!((parse(s), range), (Some(x), Some((a,b))) if (a..b).contains(&x))))
}

pub(super) fn canonical(zone: &str) -> Option<&'static str> {
    Some(match zone.to_ascii_lowercase().as_str() {
        "utc" => "UTC",
        "america/new_york" | "est5edt" => "America/New_York",
        "australia/lord_howe" => "Australia/Lord_Howe",
        "asia/kolkata" => "Asia/Kolkata",
        "est" => "-05:00",
        _ => return None,
    })
}

/// DuckDB chooses the later instant during a fold, including half-hour transitions.
pub(super) fn timezone(
    zone: &Value,
    arg: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(TEMPORAL_RULE);
    let invalid = || {
        outside(
            "timezone",
            "expected a supported zone and a known timestamp in range".to_owned(),
        )
    };
    let (sql, ty) = expression(arg, input, log)?;
    let result = match ty {
        DuckdbType::Timestamp => DuckdbType::TimestampTz,
        DuckdbType::TimestampTz => DuckdbType::Timestamp,
        _ => return Err(invalid()),
    };
    let target = cast_type(result, result)?;
    let mut start = "1960-01-01";
    let mut resolve = |name: &str| {
        if name.eq_ignore_ascii_case("EST5EDT") {
            start = "1970-01-01";
        }
        canonical(name).ok_or_else(invalid)
    };
    let zone = if zone.get("column").is_some() {
        let (key, kind) = expression(zone, input, log)?;
        if kind != DuckdbType::Varchar {
            return Err(invalid());
        }
        let values = known(zone, input)?;
        if values.is_empty() {
            return Ok((format!("CAST(NULL AS {target})"), result));
        }
        let mut case = format!("CASE {key}");
        for value in values {
            let literal = string_literal(value);
            let zone = if ty == DuckdbType::TimestampTz && (value.is_empty() || !value.is_ascii()) {
                &literal
            } else {
                &string_literal(resolve(value)?)
            };
            case.push_str(&format!(" WHEN {literal} THEN {zone}"));
        }
        format!("{case} END")
    } else {
        let zone = resolve(literal(zone)?)?;
        if matches!(zone, "UTC") {
            return Ok((format!("CAST({sql} AS {target})"), result));
        }
        string_literal(zone)
    };
    if !bounded(arg, ty, input, start)? {
        return Err(invalid());
    }
    let value = if ty == DuckdbType::TimestampTz {
        format!("CAST(FROM_UTC_TIMESTAMP({sql}, {zone}) AS TIMESTAMP_NTZ)")
    } else {
        let local = format!("CAST({sql} AS TIMESTAMP)");
        let early = format!("TO_UTC_TIMESTAMP({local}, {zone})");
        let hour = format!("TIMESTAMPADD(HOUR, 1, {early})");
        let half = format!("TIMESTAMPADD(MINUTE, 30, {early})");
        format!(
            "CASE WHEN FROM_UTC_TIMESTAMP({hour}, {zone}) = {local} THEN {hour} WHEN FROM_UTC_TIMESTAMP({half}, {zone}) = {local} THEN {half} ELSE {early} END"
        )
    };
    Ok((value, result))
}

pub(super) fn duration(span: Span) -> Option<i64> {
    if span.months != 0 {
        return None;
    }
    span.days
        .checked_mul(MICROS_PER_DAY)?
        .checked_add(span.micros)
}

fn offset_micros(node: &Value) -> Option<i64> {
    let Ok(span) = interval_span(node.get("interval")?) else {
        return None;
    };
    duration(span)
}

fn bucket_sql(
    width: Span,
    (value, ty): (&str, DuckdbType),
    extra: &[Value],
    early_date: bool,
) -> Option<String> {
    let timestamp = format!("CAST({value} AS TIMESTAMP)");
    if width.months == 1 && width.days == 0 && width.micros == 0 {
        let shift = match extra {
            [] => 0,
            [offset] => offset_micros(offset)?,
            _ => return None,
        };
        if shift == 0 {
            return Some(format!("DATE_TRUNC('MONTH', {timestamp})"));
        }
        if early_date || shift.unsigned_abs() > (31 * MICROS_PER_DAY) as u64 {
            return None;
        }
        return Some(format!(
            "TIMESTAMPADD(MICROSECOND, {shift}L, DATE_TRUNC('MONTH', TIMESTAMPADD(MICROSECOND, {}L, {timestamp})))",
            -shift
        ));
    }
    let step = duration(width)?;
    if !(1..=366 * MICROS_PER_DAY).contains(&step)
        || ty == DuckdbType::TimestampTz && width.days != 0 && width.micros != 0
    {
        return None;
    }
    let default = naive_instant("2000-01-03")?;
    let origin = match extra {
        [] => default,
        [node] if node.get("interval").is_some() => default.checked_add(offset_micros(node)?)?,
        [node]
            if ty == DuckdbType::TimestampTz
                && width.days == 1
                && matches!(literal(node), Ok("America/New_York")) =>
        {
            return Some(format!(
                "TO_UTC_TIMESTAMP(DATE_TRUNC('DAY', FROM_UTC_TIMESTAMP({timestamp}, 'America/New_York')), 'America/New_York')"
            ));
        }
        [node]
            if matches!(
                (ty, node["literal"]["literal_type"].as_str()),
                (DuckdbType::Date, Some("date")) | (DuckdbType::Timestamp, Some("timestamp"))
            ) =>
        {
            naive_instant(node["literal"]["value"].as_str()?)?
        }
        _ => return None,
    };
    let origin = origin.rem_euclid(step);
    if early_date && origin != naive_instant("0001-01-01")?.rem_euclid(step) {
        return None;
    }
    let micros = format!("UNIX_MICROS({timestamp})");
    Some(format!(
        "TIMESTAMP_MICROS({micros} - PMOD({micros} - {origin}L, {step}L))"
    ))
}

pub(super) fn bucket(
    args: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let invalid = || {
        outside(
            "time_bucket",
            "expected a positive supported interval and finite calendar input".to_owned(),
        )
    };
    let [width, arg, extra @ ..] = args else {
        return Err(invalid());
    };
    if let Ok((key, _)) = column(&arg["column"], &input.columns)
        && input.infinite.contains(&key)
    {
        return Err(outside(
            "time_bucket",
            "Databricks cannot represent an infinite date or timestamp bucket".to_owned(),
        ));
    }
    let (value, ty) = expression(arg, input, log)?;
    if !matches!(
        ty,
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
    ) {
        return Err(invalid());
    }
    let early_date = !bounded(arg, ty, input, "1960-01-01")?;
    let at_start = early_date && known(arg, input)?.iter().any(|s| s.starts_with("0001-"));
    let unsupported = || {
        if at_start {
            outside(
                "time_bucket",
                "cannot prove the bucket stays in the supported calendar; flooring can cross into BC".to_owned(),
            )
        } else {
            invalid()
        }
    };
    if early_date && (ty != DuckdbType::Date || !bounded(arg, ty, input, "0001-01-01")?) {
        return Err(unsupported());
    }
    let target = cast_type(ty, ty)?;
    let emit = |span| bucket_sql(span, (&value, ty), extra, early_date).ok_or_else(unsupported);
    let sql = if let Some(interval) = width.get("interval") {
        emit(interval_span(interval)?)?
    } else {
        let (key, kind) = expression(width, input, log)?;
        if kind != DuckdbType::Interval || !extra.is_empty() {
            return Err(invalid());
        }
        let values = known(width, input)?;
        if values.is_empty() {
            return Ok((format!("CAST(NULL AS {target})"), ty));
        }
        let mut sql = format!("CASE {key}");
        for text in values {
            let span = interval_text(text).ok_or_else(invalid)?;
            sql.push_str(&format!(
                " WHEN {} THEN {}",
                interval_sql(span),
                emit(span)?
            ));
        }
        format!("{sql} END")
    };
    Ok((format!("CAST({sql} AS {target})"), ty))
}
