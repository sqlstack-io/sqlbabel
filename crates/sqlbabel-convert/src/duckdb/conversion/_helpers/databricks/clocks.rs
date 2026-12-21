//! Clock comparisons use one query-start instant in the UTC session.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, expression};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::temporal::interval;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{bare_column, field, understood};
use crate::duckdb::conversion::constants::{MICROS_PER_DAY, NANOSECOND_YEARS, TEMPORAL_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const UTC_STAMP: &str = "CAST(timezone('UTC', get_current_timestamp()) AS TIMESTAMP_NS)";
const UTC_TIME: &str =
    "CAST(CAST(get_current_timestamp() AT TIME ZONE 'UTC' AS TIMESTAMP_NS) AS TIME_NS)";

/// Millisecond truncation does not change whole seconds.
fn seconds_formula(node: &Value, sql: String) -> Result<Option<String>, Refusal> {
    if matches_formula(node, &sql)? {
        return Ok(Some(sql));
    }
    let millis = sql.replace("get_current_timestamp()", "date_trunc('ms', now())");
    Ok(matches_formula(node, &millis)?.then_some(millis))
}

fn clock_seconds(node: &Value, time: bool) -> Result<Option<(String, String)>, Refusal> {
    if time {
        let wrapped = "CAST(make_timestamp_ns(((epoch_us(timezone('UTC', get_current_timestamp())) % 86400000000 + 86400000000) % 86400000000 * 1000)) AS TIME_NS)";
        for clock in [UTC_TIME, wrapped] {
            let seconds = format!("epoch_ns({clock}) // 1000000000");
            if let Some(seconds) = seconds_formula(node, seconds)? {
                return Ok(Some((
                    seconds,
                    format!(
                        "(PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), {MICROS_PER_DAY}L) DIV 1000000L)"
                    ),
                )));
            }
        }
    } else {
        for clock in [UTC_STAMP, "(get_current_timestamp() AT TIME ZONE 'UTC')"] {
            let ns = format!("epoch_ns({clock})");
            let seconds = format!(
                "({ns} // 1000000000 - (CASE WHEN {ns} % 1000000000 < 0 THEN 1 ELSE 0 END))"
            );
            if let Some(seconds) = seconds_formula(node, seconds)? {
                return Ok(Some((
                    seconds,
                    "UNIX_SECONDS(CURRENT_TIMESTAMP())".to_owned(),
                )));
            }
        }
    }
    Ok(None)
}

fn clock_distance(node: &Value) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let cast = &node["cast"];
    let function = &cast["this"]["function"];
    let Some(diff) = function["args"][0]["cast"]["this"]["paren"]["this"].get("sub") else {
        return Ok(None);
    };
    let (precision, time) = match cast["to"]["precision"].as_u64() {
        Some(9) => (9, true),
        Some(18) => (18, false),
        _ => return Ok(None),
    };
    let shape = |a: &str, b: &str| {
        format!("CAST(abs(CAST(({a} - {b}) AS DECIMAL({precision},0))) AS DECIMAL({precision},0))")
    };
    let Some((left, a)) = clock_seconds(&diff["left"], time)? else {
        return Ok(None);
    };
    let Some((right, b)) = clock_seconds(&diff["right"], time)? else {
        return Ok(None);
    };
    if !matches_formula(node, &shape(&left, &right))? {
        return Ok(None);
    }
    Ok(Some((
        shape(&a, &b),
        DuckdbType::Decimal {
            precision,
            scale: 0,
        },
    )))
}

/// Midnight and the statement clock never introduce sub-microsecond digits.
fn nano_operand(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let cast = &node["cast"];
    let time = match cast["to"]["name"].as_str() {
        Some("TIME_NS") => true,
        Some("TIMESTAMP_NS") => false,
        _ => return clock_distance(node),
    };
    let clock = if time { UTC_TIME } else { UTC_STAMP };
    let instant = if matches_formula(node, clock)? {
        Some("CURRENT_TIMESTAMP()")
    } else if matches_formula(
        node,
        &clock.replace("get_current_timestamp()", "date_trunc('ms', now())"),
    )? {
        Some("DATE_TRUNC('MILLISECOND', CURRENT_TIMESTAMP())")
    } else {
        None
    };
    if let Some(instant) = instant {
        return Ok(Some(if time {
            (
                format!("PMOD(UNIX_MICROS({instant}), {MICROS_PER_DAY}L)"),
                DuckdbType::Time,
            )
        } else {
            (
                format!("CAST({instant} AS TIMESTAMP_NTZ)"),
                DuckdbType::Timestamp,
            )
        }));
    }
    let day = if time {
        &cast["this"]["function"]["args"][0]["paren"]["this"]["mod"]["left"]["paren"]["this"]["add"]
            ["left"]["mod"]["left"]["function"]["args"][0]["cast"]["this"]
    } else {
        &cast["this"]
    };
    let Some(column) = day.get("column") else {
        return Ok(None);
    };
    let (key, DuckdbType::Date) = bound_column(column, input)? else {
        return Ok(None);
    };
    let Some((_, days)) = input.text_values.iter().find(|(k, _)| *k == key) else {
        return Ok(None);
    };
    if !days.iter().all(|s| {
        s.get(..4).is_some_and(|y| {
            y.parse::<u16>()
                .is_ok_and(|year| (NANOSECOND_YEARS.0..=NANOSECOND_YEARS.1).contains(&year))
        }) && s.as_bytes().get(4) == Some(&b'-')
    }) {
        return Ok(None);
    }
    let stamp = format!("CAST({} AS TIMESTAMP_NS)", qualified(column)?);
    let (expected, sql, ty) = if time {
        (
            format!(
                "CAST(make_timestamp_ns(((epoch_ns({stamp}) % 86400000000000 + 86400000000000) % 86400000000000)) AS TIME_NS)"
            ),
            format!("CASE WHEN `{key}` IS NOT NULL THEN 0L END"),
            DuckdbType::Time,
        )
    } else {
        (
            stamp,
            format!("CAST(`{key}` AS TIMESTAMP_NTZ)"),
            DuckdbType::Timestamp,
        )
    };
    Ok(matches_formula(node, &expected)?.then_some((sql, ty)))
}

/// Compare instants directly only when the nanosecond multiplier and midnight cast agree.
pub(super) fn midnight_before_clock(
    left: &Value,
    right: &Value,
    input: &DatabricksInput,
) -> Result<Option<String>, Refusal> {
    let Ok((name, [stamp])) = scalar(&left["function"]) else {
        return Ok(None);
    };
    if !matches!(name.as_str(), "epoch_ns")
        || !matches_formula(right, "epoch_us(date_trunc('ms', now()))::HUGEINT*1000")?
    {
        return Ok(None);
    }
    let Some((day, DuckdbType::Timestamp)) = nano_operand(stamp, input)? else {
        return Ok(None);
    };
    Ok(Some(format!(
        "({day} < CAST(DATE_TRUNC('MILLISECOND', CURRENT_TIMESTAMP()) AS TIMESTAMP_NTZ))"
    )))
}

pub(super) fn operand(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Date, Time, Timestamp, TimestampTz};
    if node.get("function").is_some() && matches_formula(node, "date_trunc('ms', now())")? {
        let _rule = log.rule(TEMPORAL_RULE);
        return Ok((
            "DATE_TRUNC('MILLISECOND', CURRENT_TIMESTAMP())".to_owned(),
            TimestampTz,
        ));
    }
    if node.get("cast").is_some()
        && let Some(result) = nano_operand(node, input)?
    {
        let _rule = log.rule(TEMPORAL_RULE);
        return Ok(result);
    }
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
