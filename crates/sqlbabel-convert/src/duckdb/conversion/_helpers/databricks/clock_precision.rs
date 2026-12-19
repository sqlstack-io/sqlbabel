//! Direct time results with a different declared precision on Databricks.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{CLOCK_PRECISION, NANOSECOND_TRUNCATION};

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::date_functions::EPOCH_MICROS_RANGE;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    digit_value, naive_instant, split_offset, time_micros, unit_type, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::{
    CAST_RULE, MAX_FRACTION_DIGITS, MICROS_PER_DAY, MICROS_PER_SECOND, MINUTES_PER_HOUR,
    NANOSECOND_DIGITS, NANOSECOND_YEARS, OFFSET_HOURS_LIMIT, SECONDS_PER_MINUTE, TEMPORAL_RULE,
    TIMETZ_OFFSET_BITS,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

pub(super) fn reading(text: &str, ty: DuckdbType, digits: usize) -> Option<String> {
    let mut value = text.to_owned();
    if let Some((prefix, tail)) = text.split_once('.') {
        let len = tail.bytes().take_while(u8::is_ascii_digit).count();
        if len > NANOSECOND_DIGITS || len == 0 {
            return None;
        }
        if len > MAX_FRACTION_DIGITS {
            value = format!("{prefix}.{}{}", &tail[..MAX_FRACTION_DIGITS], &tail[len..]);
        }
    }
    if ty == DuckdbType::Time {
        let micros = time_micros(&value)?;
        return (micros < MICROS_PER_DAY)
            .then(|| format!("CAST(TIMESTAMP_MICROS({micros}L) AS TIME(6))"));
    }
    if digits == NANOSECOND_DIGITS {
        let year = digit_value(value.get(..4)?)?;
        if !(NANOSECOND_YEARS.0..=NANOSECOND_YEARS.1).contains(&year) {
            return None;
        }
    }
    if ty == DuckdbType::TimestampTz {
        let (_, offset) = value.rsplit_once(['+', '-'])?;
        if !matches!(offset.len(), 2 | 4) || !offset.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return Some(format!("TIMESTAMP_MICROS({}L)", zoned_instant(&value)?));
    }
    let mut micros = naive_instant(&value)?;
    if digits < MAX_FRACTION_DIGITS {
        let unit = MICROS_PER_SECOND / 10_i64.pow(digits as u32);
        micros = (micros + micros.signum() * (unit / 2)) / unit * unit;
    }
    (EPOCH_MICROS_RANGE.0..=EPOCH_MICROS_RANGE.1)
        .contains(&micros)
        .then(|| format!("CAST(TIMESTAMP_MICROS({micros}L) AS TIMESTAMP_NTZ)"))
}

/// DuckDB biases UTC microseconds by the largest legal offset and breaks ties by offset.
pub(super) fn time_sort_key(cast: &Value) -> Result<i64, Refusal> {
    understood(cast, "cast", &["this", "to"])?;
    let ty = &cast["to"];
    understood(ty, "type", &["data_type", "timezone"])?;
    let invalid = || {
        outside(
            "timetz_byte_comparable",
            "expected an explicit fixed-offset TIME literal".to_owned(),
        )
    };
    let text = literal(&cast["this"])?;
    let (clock, minutes) = split_offset(text).ok_or_else(invalid)?;
    let offset = &text[clock.len()..];
    if !matches!(ty["data_type"].as_str(), Some("time"))
        || ty["timezone"] != true
        || !matches!(
            offset.as_bytes(),
            [b'+' | b'-', b'0'..=b'9', b'0'..=b'9']
                | [
                    b'+' | b'-',
                    b'0'..=b'9',
                    b'0'..=b'9',
                    b':',
                    b'0'..=b'9',
                    b'0'..=b'9'
                ]
        )
    {
        return Err(invalid());
    }
    let micros = time_micros(clock).ok_or_else(invalid)?;
    let bias = (OFFSET_HOURS_LIMIT * MINUTES_PER_HOUR - minutes) * SECONDS_PER_MINUTE - 1;
    let normalized = micros + bias * MICROS_PER_SECOND;
    normalized
        .checked_mul(1_i64 << TIMETZ_OFFSET_BITS)
        .and_then(|key| key.checked_add(bias))
        .ok_or_else(invalid)
}

/// Check integer tokens because the timestamps adjacent to infinity round to the same DOUBLE.
fn checked_epoch(with: &Value, index: usize, nanos: bool) -> bool {
    let Some([cte]) = with["ctes"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let mut rows = vec![&cte["this"]];
    let mut reserved = false;
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["left"], &union["right"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"];
        let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
        if value.get("null").is_some() {
            continue;
        }
        let literal = &value.get("neg").map_or(value, |neg| &neg["this"])["literal"];
        let Some(text) = literal["value"].as_str() else {
            return false;
        };
        let Ok(mut n) = text.parse::<i128>() else {
            return false;
        };
        if value.get("neg").is_some() {
            n = n.saturating_neg();
        }
        let Ok(n) = i64::try_from(n) else {
            return false;
        };
        if n.unsigned_abs() == i64::MAX as u64 {
            reserved = true;
        } else if nanos {
            if n.checked_sub(n.rem_euclid(1_000)).is_none() {
                return false;
            }
        } else if !(EPOCH_MICROS_RANGE.0..=EPOCH_MICROS_RANGE.1).contains(&n) {
            return false;
        }
    }
    nanos || reserved
}

/// Count one extra tick for the reserved endpoints before reducing precision.
pub(super) fn epoch_result(
    node: &Value,
    with: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Ok((op, [arg])) = scalar(&node["function"]) else {
        return Ok(None);
    };
    if !matches!(
        op.as_str(),
        "make_timestamp_ns" | "make_timestamp" | "make_timestamptz"
    ) || input.generated.is_some()
        || input.relation.is_none()
    {
        return Ok(None);
    }
    let Ok((key, DuckdbType::BIGINT)) = column(&arg["column"], &input.columns) else {
        return Ok(None);
    };
    let nanos = matches!(op.as_str(), "make_timestamp_ns");
    if !input
        .columns
        .iter()
        .position(|(k, _)| *k == key)
        .is_some_and(|index| checked_epoch(with, index, nanos))
    {
        return Ok(None);
    }
    let _rule = log.rule(TEMPORAL_RULE);
    let checked = format!(
        "IF(ABS(`{key}`) = {}L, ABS(`{key}`) + 1L, `{key}`)",
        i64::MAX
    );
    let micros = if nanos {
        log.divergence(NANOSECOND_TRUNCATION, "fn:make_timestamp_ns");
        format!("CAST(FLOOR(CAST({checked} AS DECIMAL(20,0)) / 1000) AS BIGINT)")
    } else {
        checked
    };
    let stamp = format!("TIMESTAMP_MICROS({micros})");
    Ok(Some(if matches!(op.as_str(), "make_timestamptz") {
        (stamp, DuckdbType::TimestampTz)
    } else {
        (
            format!("CAST({stamp} AS TIMESTAMP_NTZ)"),
            DuckdbType::Timestamp,
        )
    }))
}

pub(super) fn clock_precision(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let cast = &node["cast"];
    let to = &cast["to"];
    let Some((ty, digits)) = unit_type(to) else {
        return Ok(None);
    };
    understood(cast, "cast", &["this", "to"])?;
    understood(to, "type", &["data_type", "name", "spelling"])?;
    let invalid = || {
        outside(
            "cast",
            "expected finite literal clock readings in range".to_owned(),
        )
    };
    let source = &cast["this"];
    let convert = |text: &str| reading(text, ty, digits).ok_or_else(invalid);
    let sql = if let Ok(text) = literal(source) {
        let sql = convert(text)?;
        if ty == DuckdbType::Timestamp
            && digits == NANOSECOND_DIGITS
            && !text.split_once('.').is_some_and(|(_, fraction)| {
                fraction
                    .bytes()
                    .skip(MAX_FRACTION_DIGITS)
                    .any(|b| b != b'0')
            })
        {
            return Err(outside(
                "cast",
                "nanosecond_truncation cannot preserve the declared TIMESTAMP_NS precision when no value digits are truncated".to_owned(),
            ));
        }
        sql
    } else {
        let (key, source_type) = column(&source["column"], &input.columns)?;
        if source_type != DuckdbType::Varchar {
            return Err(invalid());
        }
        let (_, values) = input
            .text_values
            .iter()
            .find(|(name, _)| *name == key)
            .ok_or_else(invalid)?;
        if values.is_empty() {
            let name = match ty {
                DuckdbType::Time => "TIME(6)",
                DuckdbType::TimestampTz => "TIMESTAMP",
                _ => "TIMESTAMP_NTZ",
            };
            format!("CAST(NULL AS {name})")
        } else {
            let mut sql = format!("CASE `{key}`");
            for text in values {
                sql.push_str(&format!(
                    " WHEN {} THEN {}",
                    string_literal(text),
                    convert(text)?
                ));
            }
            format!("{sql} END")
        }
    };
    let _rule = log.rule(CAST_RULE);
    log.divergence(
        if digits == NANOSECOND_DIGITS {
            NANOSECOND_TRUNCATION
        } else {
            CLOCK_PRECISION
        },
        "node:cast",
    );
    Ok(Some((sql, ty)))
}
