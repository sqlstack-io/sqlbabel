//! Direct time results with a different declared precision on Databricks.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{CLOCK_PRECISION, NANOSECOND_TRUNCATION};

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::date_functions::EPOCH_MICROS_RANGE;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    digit_value, naive_instant, split_offset, time_micros, unit_type, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::{
    CAST_RULE, MAX_FRACTION_DIGITS, MICROS_PER_DAY, MICROS_PER_SECOND, MINUTES_PER_HOUR,
    NANOSECOND_DIGITS, NANOSECOND_YEARS, OFFSET_HOURS_LIMIT, SECONDS_PER_MINUTE,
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
        convert(text)?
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
