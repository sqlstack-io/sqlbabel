//! Literal series use an exact row count. RANGE excludes the end, GENERATE_SERIES includes it.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::buckets::duration;
use crate::duckdb::conversion::_helpers::databricks::expressions::expression;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::lists::element_type;
use crate::duckdb::conversion::_helpers::databricks::temporal::interval_span;
use crate::duckdb::conversion::_helpers::expressions::temporal::{naive_instant, zoned_instant};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn integer(node: &Value) -> Option<i64> {
    let literal = &node.get("neg").map_or(node, |neg| &neg["this"])["literal"];
    if !matches!(literal["literal_type"].as_str(), Some("number")) {
        return None;
    }
    let Ok(value) = literal["value"].as_str()?.parse::<i32>() else {
        return None;
    };
    let n = i64::from(value);
    Some(if node.get("neg").is_some() { -n } else { n })
}

fn stamp(node: &Value, ty: DuckdbType) -> Option<i64> {
    let literal = &node.get("cast").map_or(node, |cast| &cast["this"])["literal"];
    let text = literal["value"].as_str()?;
    match ty {
        DuckdbType::Timestamp => naive_instant(text),
        DuckdbType::TimestampTz => zoned_instant(text),
        _ => None,
    }
}

fn bounds(args: &[Value], ty: DuckdbType) -> Option<(i64, i64, i64)> {
    match args {
        [end] => Some((0, integer(end)?, 1)),
        [start, end] => Some((integer(start)?, integer(end)?, 1)),
        [start, end, step] if step.get("interval").is_some() => {
            let Ok(span) = interval_span(&step["interval"]) else {
                return None;
            };
            Some((stamp(start, ty)?, stamp(end, ty)?, duration(span)?))
        }
        [start, end, step] => Some((integer(start)?, integer(end)?, integer(step)?)),
        _ => None,
    }
}

pub(super) fn source(
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, String, DuckdbType), Refusal> {
    let (op, args) = scalar(call)?;
    let invalid = || {
        outside(
            "from",
            "expected a finite literal series with a nonzero fixed step or a list".to_owned(),
        )
    };
    if let ("unnest", [arg]) = (op.as_str(), args) {
        let (sql, ty) = expression(arg, input, log)?;
        return Ok((format!("EXPLODE({sql})"), op, element_type(ty)?));
    }
    if !matches!(op.as_str(), "range" | "generate_series") {
        return Err(invalid());
    }
    let mut ty = DuckdbType::BIGINT;
    if let [a, b, step] = args
        && step.get("interval").is_some()
    {
        ty = expression(a, input, log)?.1;
        if expression(b, input, log)?.1 != ty {
            return Err(invalid());
        }
    }
    let (start, end, step) = bounds(args, ty).ok_or_else(invalid)?;
    if step == 0 || step == i64::MIN {
        return Err(invalid());
    }
    let count = if (start < end && step < 0) || (start > end && step > 0) {
        0
    } else {
        let width = start.abs_diff(end);
        if matches!(op.as_str(), "range") {
            width.div_ceil(step.unsigned_abs())
        } else {
            width / step.unsigned_abs() + 1
        }
    };
    let term = format!("{start}L + id * ({step}L)");
    let value = match ty {
        DuckdbType::Timestamp => format!("CAST(TIMESTAMP_MICROS({term}) AS TIMESTAMP_NTZ)"),
        DuckdbType::TimestampTz => format!("TIMESTAMP_MICROS({term})"),
        _ => term,
    };
    Ok((
        format!("(SELECT {value} AS `{op}` FROM RANGE({count}))"),
        op,
        ty,
    ))
}
