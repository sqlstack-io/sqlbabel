//! Row-by-row value comparison.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::comparison::models::{Mismatch, MismatchKind, RowOrder};
use crate::values::main::canonical_rows::canonical_rows;
use crate::values::models::{CanonicalValue, ResultSet};

pub(crate) struct RowRules {
    pub(crate) order: RowOrder,
    pub(crate) float32_ulps: u32,
    pub(crate) float64_ulps: u32,
    /// Wider 64-bit float limits for single columns, by position.
    pub(crate) float64_column_ulps: BTreeMap<usize, u64>,
    /// Columns holding array text compared as their elements in any order, by position.
    pub(crate) unordered_columns: BTreeSet<usize>,
    pub(crate) ignore_zone_labels: bool,
    /// Columns holding VARIANT text, compared without the whitespace outside JSON strings.
    pub(crate) json_columns: Vec<bool>,
}

pub(crate) fn compare_rows(
    expected: &ResultSet,
    actual: &ResultSet,
    rules: &RowRules,
) -> Result<(), Mismatch> {
    let mut expected_rows = decoded(expected, rules)?;
    let mut actual_rows = decoded(actual, rules)?;
    if expected_rows.len() != actual_rows.len() {
        return Err(Mismatch {
            kind: MismatchKind::RowCount,
            detail: format!(
                "recorded {} rows, compared result has {}",
                expected_rows.len(),
                actual_rows.len()
            ),
        });
    }
    if rules.order == RowOrder::Bag {
        expected_rows.sort();
        actual_rows.sort();
    }
    for (row, (expected_row, actual_row)) in expected_rows.iter().zip(&actual_rows).enumerate() {
        for (column, (expected_value, actual_value)) in
            expected_row.iter().zip(actual_row).enumerate()
        {
            if !values_match(expected_value, actual_value, column, rules) {
                return Err(Mismatch {
                    kind: MismatchKind::Value,
                    detail: format!(
                        "row {row}, column {column}: recorded {expected_value:?}, compared {actual_value:?}"
                    ),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn decoded(
    result: &ResultSet,
    rules: &RowRules,
) -> Result<Vec<Vec<CanonicalValue>>, Mismatch> {
    let rows = canonical_rows(result).map_err(|detail| Mismatch {
        kind: MismatchKind::Unsupported,
        detail,
    })?;
    let mut normalised_rows: Vec<Vec<CanonicalValue>> = Vec::with_capacity(rows.len());
    for row in rows {
        normalised_rows.push(normalised_row(row, rules));
    }
    Ok(normalised_rows)
}

fn normalised_row(row: Vec<CanonicalValue>, rules: &RowRules) -> Vec<CanonicalValue> {
    row.into_iter()
        .enumerate()
        .map(|(index, value)| normalised(value, index, rules))
        .collect()
}

pub(crate) fn normalised(value: CanonicalValue, index: usize, rules: &RowRules) -> CanonicalValue {
    match value {
        CanonicalValue::Text(text) if rules.unordered_columns.contains(&index) => {
            CanonicalValue::Text(sorted_elements(&text).unwrap_or(text))
        }
        CanonicalValue::Text(text) if rules.json_columns.get(index).copied().unwrap_or(false) => {
            CanonicalValue::Text(compact_json(&text))
        }
        timestamp if rules.ignore_zone_labels => without_zone_label(timestamp),
        other => other,
    }
}

/// A JSON array's elements in one order, each in its scalar form, sorted with duplicates kept; `None` unless `text` is a JSON array.
fn sorted_elements(text: &str) -> Option<String> {
    let Ok(Value::Array(elements)) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    let mut forms: Vec<Option<String>> = elements.iter().map(element_form).collect();
    forms.sort();
    serde_json::to_string(&forms).ok()
}

/// An array element's scalar form: `None` for null, a number or a string as [`scalar_form`] writes it, else its compact JSON.
fn element_form(element: &Value) -> Option<String> {
    match element {
        Value::Null => None,
        Value::String(text) => Some(scalar_form(text)),
        Value::Number(number) => Some(scalar_form(&number.to_string())),
        other => Some(other.to_string()),
    }
}

/// A decimal number's digits without a `+`, leading zeros, trailing fraction zeros or the sign of zero; any other text as it is.
fn scalar_form(text: &str) -> String {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let numeric = !whole.is_empty()
        && !digits.ends_with('.')
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.bytes().all(|byte| byte.is_ascii_digit());
    if !numeric {
        return text.to_owned();
    }
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let magnitude = match (whole.is_empty(), fraction.is_empty()) {
        (true, true) => return "0".to_owned(),
        (true, false) => format!("0.{fraction}"),
        (false, true) => whole.to_owned(),
        (false, false) => format!("{whole}.{fraction}"),
    };
    match negative {
        true => format!("-{magnitude}"),
        false => magnitude,
    }
}

/// JSON text without the whitespace outside strings.
fn compact_json(text: &str) -> String {
    let mut compact = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for character in text.chars() {
        match (in_string, escaped, character) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') | (false, _, '"') => in_string = !in_string,
            (false, _, ' ' | '\n' | '\r' | '\t') => continue,
            _ => {}
        }
        compact.push(character);
    }
    compact
}

fn without_zone_label(value: CanonicalValue) -> CanonicalValue {
    match value {
        CanonicalValue::Timestamp {
            nanos,
            zone: Some(_),
        } => CanonicalValue::Timestamp {
            nanos,
            zone: Some(String::new()),
        },
        other => other,
    }
}

pub(crate) fn values_match(
    expected: &CanonicalValue,
    actual: &CanonicalValue,
    column: usize,
    rules: &RowRules,
) -> bool {
    let float64_ulps = rules
        .float64_column_ulps
        .get(&column)
        .map_or(u64::from(rules.float64_ulps), |limit| {
            (*limit).max(u64::from(rules.float64_ulps))
        });
    match (expected, actual) {
        (CanonicalValue::Float32(left), CanonicalValue::Float32(right))
            if rules.float32_ulps > 0 =>
        {
            ulps_apart(i64::from(ordered32(*left)), i64::from(ordered32(*right)))
                <= u64::from(rules.float32_ulps)
        }
        (CanonicalValue::Float64(left), CanonicalValue::Float64(right))
            if float64_ulps > 0 && comparable_by_ulps(*left, *right) =>
        {
            ulps_apart(ordered64(*left), ordered64(*right)) <= float64_ulps
        }
        _ => expected == actual,
    }
}

/// Whether two 64-bit floats are both finite with one sign, the only pairs a tolerance applies to.
fn comparable_by_ulps(left: u64, right: u64) -> bool {
    let (left, right) = (f64::from_bits(left), f64::from_bits(right));
    left.is_finite() && right.is_finite() && left.is_sign_negative() == right.is_sign_negative()
}

fn ordered32(bits: u32) -> i32 {
    let signed = i32::from_ne_bytes(bits.to_ne_bytes());
    if signed < 0 {
        i32::MIN - signed
    } else {
        signed
    }
}

fn ordered64(bits: u64) -> i64 {
    let signed = i64::from_ne_bytes(bits.to_ne_bytes());
    if signed < 0 {
        i64::MIN - signed
    } else {
        signed
    }
}

fn ulps_apart(left: i64, right: i64) -> u64 {
    left.abs_diff(right)
}
