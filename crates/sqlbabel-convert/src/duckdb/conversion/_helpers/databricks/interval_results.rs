//! Only a final projection may replace DuckDB's combined interval with an ANSI interval.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::INTERVAL_RESULT;

use crate::duckdb::conversion::_helpers::databricks::expressions::column;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::interval_fields::fields;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::temporal::interval_span;
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_text;
use crate::duckdb::conversion::_helpers::expressions::temporal::{naive_instant, zoned_instant};
use crate::duckdb::conversion::_helpers::support::tree::{outside, outside_function, understood};
use crate::duckdb::conversion::constants::{
    DOUBLE_ZERO, MAX_INTERVAL_MICROS, MICROS_PER_DAY, MICROS_PER_MINUTE, TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Span};

/// Preserve native overflow with integer casts before a decimal cast can silently return NULL.
fn native(unit: Span, amount: &str, values: &[Option<f64>], signed: bool) -> Option<String> {
    let calendar = unit.months != 0 || unit.days != 0;
    let narrows = |x: f64| x < f64::from(i32::MIN) || x > f64::from(i32::MAX);
    let mut amount = amount.to_owned();
    if signed && calendar && values.iter().flatten().copied().any(narrows) {
        amount = format!("CAST({amount} AS INT)");
    }
    let checked_micros = !signed && !calendar && values.iter().flatten().any(|v| !v.is_finite());
    let fits = |factor: i64, limit: i64| {
        values.iter().flatten().all(|value| {
            if checked_micros && !value.is_finite() {
                return true;
            }
            if signed {
                if value.fract() != DOUBLE_ZERO {
                    return false;
                }
                if calendar && narrows(*value)
                    || !calendar
                        && factor >= MICROS_PER_MINUTE
                        && value.abs() > (i64::MAX / factor) as f64
                {
                    return true;
                }
            }
            let scaled = value * factor as f64;
            scaled.abs() <= limit as f64 && scaled.fract() == DOUBLE_ZERO
        })
    };
    match (unit.months, unit.days, unit.micros) {
        (months, 0, 0) if months != 0 && fits(months, i64::from(i32::MAX)) => Some(format!(
            "MAKE_YM_INTERVAL(0, CAST({amount} * {months}L AS INT))"
        )),
        (0, days, 0) if fits(days, MAX_INTERVAL_MICROS / MICROS_PER_DAY) => {
            Some(format!("MAKE_DT_INTERVAL(CAST({amount} * {days}L AS INT))"))
        }
        (0, 0, micros) if fits(micros, MICROS_PER_DAY - 1) => {
            let mut scaled = format!("{amount} * {micros}L");
            if checked_micros {
                scaled = format!("CAST({scaled} AS BIGINT)");
            }
            Some(format!(
                "MAKE_DT_INTERVAL(0, 0, 0, CAST({scaled} AS DECIMAL(11,0)) / 1000000)"
            ))
        }
        _ => None,
    }
}

/// ANSI day-time intervals carry whole days, unlike DuckDB's independent fields.
fn subday_difference(pair: &Value, input: &DatabricksInput) -> Option<String> {
    let operand = |node: &Value| {
        let Ok((key, DuckdbType::Interval)) = column(&node["column"], &input.columns) else {
            return None;
        };
        let (_, values) = input.text_values.iter().find(|(name, _)| *name == key)?;
        Some((key, values))
    };
    let (left, xs) = operand(&pair["left"])?;
    let (right, ys) = operand(&pair["right"])?;
    if xs.is_empty() || ys.is_empty() {
        return Some("CAST(NULL AS INTERVAL DAY TO SECOND)".to_owned());
    }
    let bounds = |values: &[String]| {
        let mut low = i64::MAX;
        let mut high = i64::MIN;
        for value in values {
            let span = interval_text(value)?;
            if span.months != 0 || span.days != 0 {
                return None;
            }
            low = low.min(span.micros);
            high = high.max(span.micros);
        }
        Some((low, high))
    };
    let (xmin, xmax) = bounds(xs)?;
    let (ymin, ymax) = bounds(ys)?;
    if xmax.checked_sub(ymin)? >= MICROS_PER_DAY || xmin.checked_sub(ymax)? <= -MICROS_PER_DAY {
        return None;
    }
    Some(format!(
        "MAKE_DT_INTERVAL(0, 0, 0, CAST(`{left}`[2] - `{right}`[2] AS DECIMAL(11,0)) / 1000000)"
    ))
}

fn duration(pair: &Value, input: &DatabricksInput) -> Option<String> {
    let mut earliest = i64::MAX;
    let mut latest = i64::MIN;
    let mut operand = |node: &Value| {
        let Ok((key, ty)) = column(&node["column"], &input.columns) else {
            return None;
        };
        let parse = match ty {
            DuckdbType::Timestamp => naive_instant,
            DuckdbType::TimestampTz => zoned_instant,
            _ => return None,
        };
        let (_, values) = input.text_values.iter().find(|(name, _)| *name == key)?;
        for value in values {
            let instant = parse(value)?;
            earliest = earliest.min(instant);
            latest = latest.max(instant);
        }
        Some((key, ty))
    };
    let (left, ty) = operand(&pair["left"])?;
    let (right, other) = operand(&pair["right"])?;
    if latest > earliest && latest.checked_sub(earliest)? > MAX_INTERVAL_MICROS {
        return None;
    }
    (ty == other).then(|| format!("(`{left}` - `{right}`)"))
}

fn parenthesized(payload: &Value, input: &DatabricksInput) -> Option<String> {
    let word = payload["unit"]["unit"].as_str()?.to_ascii_lowercase();
    let unit = interval_text(&format!("1 {word}"))?;
    let amount = &payload["this"]["paren"]["this"];
    if let Some(sum) = amount.get("add") {
        let n = integer(&sum["left"])? + integer(&sum["right"])?;
        let Ok(n) = i32::try_from(n) else {
            return None;
        };
        return native(unit, &format!("{n}L"), &[Some(f64::from(n))], true);
    }
    let Ok((key, DuckdbType::Signed { .. })) = column(&amount["column"], &input.columns) else {
        return None;
    };
    let (_, values) = input.numeric_values.iter().find(|(name, _)| *name == key)?;
    if unit.micros != 0
        && values
            .iter()
            .flatten()
            .any(|n| n.abs() > f64::from(i32::MAX))
    {
        return None;
    }
    native(unit, &format!("`{key}`"), values, true)
}

pub(super) fn interval_result(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    match ansi_result(node, input, log) {
        Ok(Some(value)) => Ok(Some(value)),
        other => fields(node, input, log).map_or(other, |value| Ok(Some(value))),
    }
}

fn ansi_result(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let (sql, construct) = if let Some(pair) = node.get("sub") {
        let Some(sql) = duration(pair, input).or_else(|| subday_difference(pair, input)) else {
            return Ok(None);
        };
        understood(pair, "sub", &["left", "right"])?;
        (sql, "node:sub".to_owned())
    } else if let Some(payload) = node.get("interval")
        && let Some(sql) = parenthesized(payload, input)
    {
        understood(payload, "interval", &["this", "unit"])?;
        understood(&payload["unit"], "unit", &["type", "unit", "use_plural"])?;
        understood(&payload["this"]["paren"], "paren", &["this"])?;
        (sql, "node:interval".to_owned())
    } else if let Some(payload) = node.get("interval") {
        let invalid = || {
            outside(
                "interval",
                "no native Databricks result without one in-range integer and unit".to_owned(),
            )
        };
        let text = payload["this"]["literal"]["value"]
            .as_str()
            .ok_or_else(invalid)?;
        let amount = if payload["unit"].is_null() {
            let (amount, unit) = text.split_once(' ').ok_or_else(invalid)?;
            if !unit.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err(invalid());
            }
            amount
        } else {
            text
        };
        if amount.starts_with('+') || amount.parse::<i32>().is_err() {
            return Err(invalid());
        }
        let Ok(span) = interval_span(payload) else {
            return Ok(None);
        };
        let Some(sql) = native(span, "1L", &[Some(1.0)], false) else {
            return Ok(None);
        };
        (sql, "node:interval".to_owned())
    } else {
        let Ok((name, [arg])) = scalar(&node["function"]) else {
            return Ok(None);
        };
        let Some(word) = name.strip_prefix("to_") else {
            return Ok(None);
        };
        if !matches!(
            word,
            "years"
                | "quarters"
                | "months"
                | "decades"
                | "centuries"
                | "millennia"
                | "weeks"
                | "days"
                | "hours"
                | "minutes"
                | "seconds"
                | "milliseconds"
                | "microseconds"
        ) {
            return Ok(None);
        }
        let invalid = || {
            outside_function(
                &name,
                "expected a single interval family in range without carrying hours into days"
                    .to_owned(),
            )
        };
        let unit = interval_text(&format!("1 {word}")).ok_or_else(invalid)?;
        let (key, ty) = column(&arg["column"], &input.columns).map_err(|_| invalid())?;
        if !matches!(ty, DuckdbType::Signed { .. })
            && !(ty == DuckdbType::Double && matches!(word, "seconds" | "milliseconds"))
        {
            return Err(invalid());
        }
        let (_, values) = input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)?;
        let sql = native(unit, &format!("`{key}`"), values, ty != DuckdbType::Double)
            .ok_or_else(invalid)?;
        (sql, format!("fn:{name}"))
    };
    let _rule = log.rule(TEMPORAL_RULE);
    log.divergence(INTERVAL_RESULT, &construct);
    Ok(Some((sql, DuckdbType::Interval)))
}
