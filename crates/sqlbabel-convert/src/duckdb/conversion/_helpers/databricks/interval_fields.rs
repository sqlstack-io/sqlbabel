//! Direct interval results that cannot share a single ANSI interval family.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_policy::policy::constants::INTERVAL_FIELDS;

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::temporal::{interval_span, interval_sql};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_text;
use crate::duckdb::conversion::_helpers::support::tree::understood;
use crate::duckdb::conversion::constants::{
    CLOCK_FIELD_DIGITS, MICROS_PER_DAY, MICROS_PER_HOUR, TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Span};

/// Check terms before combining them. DuckDB stops at the clock even if more terms follow.
pub(super) fn checked_interval(text: &str) -> Option<Span> {
    if !text.is_ascii() || text.contains('+') {
        return None;
    }
    let mut words = text.split_ascii_whitespace();
    let mut units: Vec<String> = Vec::new();
    while let Some(amount) = words.next() {
        if amount.ends_with('.') {
            return None;
        }
        if let Some((hours, rest)) = amount.split_once(':') {
            const MAX_HOUR_DIGITS: usize = 10;
            let clock = rest.split('.').next()?;
            if words.next().is_some()
                || hours.trim_start_matches('-').len() > MAX_HOUR_DIGITS
                || clock
                    .split_once(':')
                    .is_some_and(|(_, seconds)| seconds.len() > CLOCK_FIELD_DIGITS)
            {
                return None;
            }
            interval_text(amount)?;
            break;
        }
        let unit = words.next()?.to_ascii_lowercase();
        let name = unit.trim_end_matches('s');
        if units.is_empty() && words.clone().next().is_none() {
            return interval_text(text);
        }
        if amount.split('.').next()?.parse::<i32>().is_err()
            || !matches!(
                name,
                "year" | "month" | "day" | "hour" | "minute" | "second"
            )
            || units.contains(&name.to_owned())
        {
            return None;
        }
        interval_text(&format!("{amount} {unit}"))?;
        units.push(name.to_owned());
    }
    interval_text(text)
}

/// Borrow a day before borrowing a month from the earlier timestamp in UTC.
fn age(left: &str, right: &str) -> String {
    let early = format!("LEAST({left}, {right})");
    let late = format!("GREATEST({left}, {right})");
    let clock = |t: &str| format!("TIMESTAMPDIFF(MICROSECOND, DATE_TRUNC('DAY', {t}), {t})");
    let time = format!("({} - {})", clock(&late), clock(&early));
    let days = format!("(DAY({late}) - DAY({early}) - IF({time} < 0, 1, 0))");
    let months = format!("((YEAR({late}) - YEAR({early})) * 12 + MONTH({late}) - MONTH({early}))");
    let sign = format!("IF({left} < {right}, -1L, 1L)");
    format!(
        "IF({left} IS NULL OR {right} IS NULL, NULL, ARRAY(\
             {sign} * ({months} - IF({days} < 0, 1, 0)), \
             {sign} * ({days} + IF({days} < 0, DAY(LAST_DAY({early})), 0)), \
             {sign} * PMOD({time}, {MICROS_PER_DAY}L)))"
    )
}

/// Correct truncating division for negative remainders.
fn normalized(key: &str) -> String {
    let days = format!(
        "({key}[1] + ({key}[2] DIV {MICROS_PER_DAY}L) - IF({key}[2] % {MICROS_PER_DAY}L < 0, 1, 0))"
    );
    format!(
        "IF({key} IS NULL, NULL, ARRAY(CAST({key}[0] + ({days} DIV 30) - IF({days} % 30 < 0, 1, 0) AS INT), PMOD({days}, 30L), PMOD({key}[2], {MICROS_PER_DAY}L)))"
    )
}

pub(super) fn fields(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Option<(String, DuckdbType)> {
    let operand = |arg: &Value| {
        let Ok((key, ty)) = column(&arg["column"], &input.columns) else {
            return None;
        };
        (!input.infinite.contains(&key)).then(|| (format!("`{key}`"), ty))
    };
    let (sql, construct) = if let Some(payload) = node.get("interval") {
        let Ok(span) = interval_span(payload) else {
            return None;
        };
        let text = payload["this"]["literal"]["value"].as_str()?;
        if !payload["unit"].is_null() || !text.contains(' ') {
            return None;
        }
        (interval_sql(span), "node:interval")
    } else if let Some(cast) = node.get("cast") {
        let Ok(_) = understood(cast, "cast", &["this", "to"]) else {
            return None;
        };
        let Ok((key, DuckdbType::Varchar)) = column(&cast["this"]["column"], &input.columns) else {
            return None;
        };
        if !matches!(target_type(&cast["to"]), Ok(DuckdbType::Interval)) {
            return None;
        }
        let (_, values) = input.text_values.iter().find(|(name, _)| *name == key)?;
        let mut sql = "CAST(NULL AS ARRAY<BIGINT>)".to_owned();
        if !values.is_empty() {
            let mut cases = format!("CASE `{key}`");
            for value in values {
                cases.push_str(&format!(
                    " WHEN {} THEN {}",
                    string_literal(value),
                    interval_sql(checked_interval(value)?)
                ));
            }
            sql = format!("{cases} END");
        }
        (sql, "node:cast")
    } else if let Some(pair) = node.get("add").or_else(|| node.get("sub")) {
        let (kind, op, construct) = if node.get("add").is_some() {
            ("add", "+", "node:add")
        } else {
            ("sub", "-", "node:sub")
        };
        let Ok(_) = understood(pair, kind, &["left", "right"]) else {
            return None;
        };
        let (a, DuckdbType::Interval) = operand(&pair["left"])? else {
            return None;
        };
        let (b, DuckdbType::Interval) = operand(&pair["right"])? else {
            return None;
        };
        (
            format!(
                "IF({a} IS NULL OR {b} IS NULL, NULL, ARRAY(CAST({a}[0] {op} {b}[0] AS INT), CAST({a}[1] {op} {b}[1] AS INT), {a}[2] {op} {b}[2]))"
            ),
            construct,
        )
    } else {
        let Ok((name, args)) = scalar(&node["function"]) else {
            return None;
        };
        match (name.as_str(), args) {
            ("age", [left, right]) => {
                let (a, ty) = operand(left)?;
                let (b, other) = operand(right)?;
                if ty != other || !matches!(ty, DuckdbType::Timestamp | DuckdbType::TimestampTz) {
                    return None;
                }
                (age(&a, &b), "fn:age")
            }
            ("normalized_interval", [arg]) => {
                let (key, DuckdbType::Interval) = operand(arg)? else {
                    return None;
                };
                (normalized(&key), "fn:normalized_interval")
            }
            ("to_hours" | "to_microseconds", [arg]) => {
                let (key, DuckdbType::Signed { .. }) = operand(arg)? else {
                    return None;
                };
                let (scale, construct) = if matches!(name.as_str(), "to_hours") {
                    (MICROS_PER_HOUR, "fn:to_hours")
                } else {
                    (1, "fn:to_microseconds")
                };
                (
                    format!("IF({key} IS NULL, NULL, ARRAY(0L, 0L, {key} * {scale}L))"),
                    construct,
                )
            }
            _ => return None,
        }
    };
    let _rule = log.rule(TEMPORAL_RULE);
    log.divergence(INTERVAL_FIELDS, construct);
    Some((sql, DuckdbType::Interval))
}
