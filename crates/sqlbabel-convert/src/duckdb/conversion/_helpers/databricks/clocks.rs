//! Clock comparisons use one query-start instant in the UTC session.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::expression;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::temporal::interval;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{bare_column, field, understood};
use crate::duckdb::conversion::constants::{MICROS_PER_DAY, TEMPORAL_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

pub(super) fn operand(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Date, Time, Timestamp, TimestampTz};
    if let Some(span) = elapsed(node, input) {
        let _rule = log.rule(TEMPORAL_RULE);
        let (parts, _) = interval(span)?;
        return Ok((
            format!(
                "TIMESTAMPADD(MICROSECOND, -{parts}[2], TIMESTAMPADD(DAY, -{parts}[1], TIMESTAMPADD(MONTH, -{parts}[0], CURRENT_TIMESTAMP())))"
            ),
            TimestampTz,
        ));
    }
    let Some(ty) = clock(node, input) else {
        return expression(node, input, log);
    };
    let _rule = log.rule(TEMPORAL_RULE);
    let sql = match ty {
        TimestampTz => "CURRENT_TIMESTAMP()".to_owned(),
        Timestamp => "CAST(CURRENT_TIMESTAMP() AS TIMESTAMP_NTZ)".to_owned(),
        Date => "CURRENT_DATE()".to_owned(),
        Time => format!("PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), {MICROS_PER_DAY}L)"),
        _ => return expression(node, input, log),
    };
    Ok((sql, ty))
}

fn elapsed<'a>(node: &'a Value, input: &DatabricksInput) -> Option<&'a Value> {
    if let Some(sub) = node.get("sub") {
        let Ok(fields) = understood(sub, "sub", &["left", "right"]) else {
            return None;
        };
        if clock(field(fields, "left"), input)? == DuckdbType::TimestampTz {
            return field(fields, "right").get("interval");
        }
    }
    let Ok((name, args)) = scalar(node.get("function")?) else {
        return None;
    };
    match (name.as_str(), args) {
        ("ago", [span]) => span.get("interval"),
        _ => None,
    }
}

fn clock(node: &Value, input: &DatabricksInput) -> Option<DuckdbType> {
    use DuckdbType::{Date, Time, Timestamp, TimestampTz};
    if let Some(name) = bare_column(node) {
        if input
            .columns
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(&name))
            || node["column"]["name"]["quoted"] == true
        {
            return None;
        }
        return match name.to_ascii_lowercase().as_str() {
            "current_timestamp" => Some(TimestampTz),
            "current_date" => Some(Date),
            "localtimestamp" => Some(Timestamp),
            "localtime" => Some(Time),
            _ => None,
        };
    }
    if let Some(cast) = node.get("cast") {
        let Ok(fields) = understood(cast, "cast", &["this", "to"]) else {
            return None;
        };
        let value = field(fields, "this");
        let Ok(target) = target_type(field(fields, "to")) else {
            return None;
        };
        if target == Time
            && let Some(call) = value.get("function")
        {
            let Ok((name, args)) = scalar(call) else {
                return None;
            };
            if matches!(name.as_str(), "get_current_time") && args.is_empty() {
                return Some(Time);
            }
        }
        return match (clock(value, input)?, target) {
            (TimestampTz | Timestamp, Date | Timestamp) | (Timestamp, Time) => Some(target),
            _ => None,
        };
    }
    let Ok((name, args)) = scalar(node.get("function")?) else {
        return None;
    };
    match (name.as_str(), args) {
        ("now" | "transaction_timestamp" | "get_current_timestamp", []) => Some(TimestampTz),
        ("today" | "current_date", []) => Some(Date),
        ("current_localtimestamp", []) => Some(Timestamp),
        ("current_localtime", []) => Some(Time),
        _ => None,
    }
}
