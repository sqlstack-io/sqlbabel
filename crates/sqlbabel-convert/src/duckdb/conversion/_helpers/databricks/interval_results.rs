//! Only a final projection may replace DuckDB's combined interval with an ANSI interval.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::INTERVAL_RESULT;

use crate::duckdb::conversion::_helpers::databricks::expressions::column;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::temporal::interval_span;
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_text;
use crate::duckdb::conversion::_helpers::support::tree::outside_function;
use crate::duckdb::conversion::constants::{DOUBLE_ZERO, MICROS_PER_DAY, TEMPORAL_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Span};

fn native(unit: Span, amount: &str, values: &[Option<f64>]) -> Option<String> {
    let fits = |factor: i64, limit: i64| {
        values.iter().flatten().all(|value| {
            let scaled = value * factor as f64;
            scaled.abs() <= limit as f64 && scaled.fract() == DOUBLE_ZERO
        })
    };
    match (unit.months, unit.days, unit.micros) {
        (months, 0, 0) if months != 0 && fits(months, i64::from(i32::MAX)) => Some(format!(
            "MAKE_YM_INTERVAL(0, CAST({amount} * {months}L AS INT))"
        )),
        (0, days, 0) if fits(days, i64::MAX / MICROS_PER_DAY) => {
            Some(format!("MAKE_DT_INTERVAL(CAST({amount} * {days}L AS INT))"))
        }
        (0, 0, micros) if fits(micros, MICROS_PER_DAY - 1) => Some(format!(
            "MAKE_DT_INTERVAL(0, 0, 0, CAST({amount} * {micros}L AS DECIMAL(11,0)) / 1000000)"
        )),
        _ => None,
    }
}

pub(super) fn interval_result(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let (sql, construct) = if let Some(payload) = node.get("interval") {
        let Ok(span) = interval_span(payload) else {
            return Ok(None);
        };
        let Some(sql) = native(span, "1L", &[Some(1.0)]) else {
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
        let sql = native(unit, &format!("`{key}`"), values).ok_or_else(invalid)?;
        (sql, format!("fn:{name}"))
    };
    let _rule = log.rule(TEMPORAL_RULE);
    log.divergence(INTERVAL_RESULT, &construct);
    Ok(Some((sql, DuckdbType::Interval)))
}
