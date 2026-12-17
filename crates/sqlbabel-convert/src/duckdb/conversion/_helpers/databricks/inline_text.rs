//! Compute DuckDB's byte distances and Unicode mappings over closed text inputs.

use std::collections::BTreeSet;

use serde_json::Value;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use unicode_segmentation::UnicodeSegmentation;

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const MAX_PAIRS: usize = 256;
const MAX_DISTANCE_BYTES: usize = 128;
const WINKLER_THRESHOLD: f64 = 0.7;

fn texts<'a>(node: &'a Value, input: &'a DatabricksInput) -> Option<BTreeSet<&'a str>> {
    if let Some(col) = node.get("column") {
        let Ok((key, DuckdbType::Varchar)) = column(col, &input.columns) else {
            return None;
        };
        let (_, values) = input.text_values.iter().find(|(k, _)| *k == key)?;
        Some(values.iter().map(String::as_str).collect())
    } else {
        let Ok(value) = literal(node) else {
            return None;
        };
        Some(BTreeSet::from([value]))
    }
}

fn mapped(name: &str, value: &str) -> Option<String> {
    match name {
        "lower" | "lcase" => value
            .chars()
            .map(|c| match unicode_case_mapping::to_lowercase(c) {
                [0, _] => Some(c),
                [first, _] => char::from_u32(first),
            })
            .collect(),
        "upper" | "ucase" => value
            .chars()
            .map(|c| match unicode_case_mapping::to_uppercase(c) {
                [0, ..] => Some(c),
                [first, 0, _] => char::from_u32(first),
                _ if c == 'ß' => Some('ẞ'),
                _ => None,
            })
            .collect(),
        "strip_accents" => Some(
            value
                .nfd()
                .filter(|c| !is_combining_mark(*c))
                .nfc()
                .collect(),
        ),
        "nfc_normalize" => Some(value.nfc().collect()),
        "url_decode" => match percent_encoding::percent_decode_str(value).decode_utf8() {
            Ok(text) if !text.contains('\0') => Some(text.into_owned()),
            _ => None,
        },
        "reverse_graphemes" if value.is_ascii() => Some(value.chars().rev().collect()),
        "reverse_graphemes" if value.chars().all(|c| c <= '\u{36f}') => {
            Some(value.graphemes(true).rev().collect())
        }
        _ => None,
    }
}

pub(super) fn map_text(
    name: &str,
    sql: &str,
    arg: &Value,
    input: &DatabricksInput,
) -> Option<String> {
    let values = texts(arg, input)?;
    if values.is_empty() {
        return Some("CAST(NULL AS STRING)".to_owned());
    }
    let mut result = format!("CASE {sql}");
    for value in values {
        let output = mapped(name, value)?;
        result.push_str(&format!(
            " WHEN {} THEN {}",
            string_literal(value),
            string_literal(&output)
        ));
    }
    Some(format!("{result} END"))
}

fn cutoffs(node: &Value, input: &DatabricksInput) -> Option<Vec<f64>> {
    let values = if let Some(col) = node.get("column") {
        let Ok((key, DuckdbType::Double)) = column(col, &input.columns) else {
            return None;
        };
        let (_, rows) = input.numeric_values.iter().find(|(k, _)| *k == key)?;
        rows.iter().flatten().copied().collect()
    } else {
        let literal = node["literal"]["value"].as_str()?;
        let Ok(value) = literal.parse::<f64>() else {
            return None;
        };
        vec![value]
    };
    values.iter().all(|v| v.is_finite()).then_some(values)
}

/// Require fused and separate boosts to agree, and check DuckDB's pre-boost cutoff.
fn winkler(a: &[u8], b: &[u8], cutoffs: &[f64]) -> Option<f64> {
    let base = strsim::generic_jaro(&a.to_vec(), &b.to_vec());
    if base <= WINKLER_THRESHOLD {
        return Some(base);
    }
    let prefix = a.iter().zip(b).take(4).take_while(|(x, y)| x == y).count();
    let weight = prefix as f64 * 0.1;
    let score = base + weight * (1.0 - base);
    if score.to_bits() != weight.mul_add(1.0 - base, base).to_bits() {
        return None;
    }
    for &cutoff in cutoffs {
        if cutoff > WINKLER_THRESHOLD
            && cutoff <= score
            && (weight - cutoff) / (weight - 1.0) > base
        {
            return None;
        }
    }
    Some(score)
}

fn distance(name: &str, a: &[u8], b: &[u8], cutoffs: &[f64]) -> Option<String> {
    if a.len().max(b.len()) > MAX_DISTANCE_BYTES {
        return None;
    }
    let score = match name {
        "hamming" | "mismatches" => {
            if a.is_empty() || a.len() != b.len() {
                return None;
            }
            return Some(format!(
                "{}L",
                a.iter().zip(b).filter(|(x, y)| x != y).count()
            ));
        }
        "damerau_levenshtein" => {
            return Some(format!("{}L", strsim::generic_damerau_levenshtein(a, b)));
        }
        "levenshtein" | "editdist3" => {
            return Some(format!(
                "{}L",
                strsim::generic_levenshtein(&a.to_vec(), &b.to_vec())
            ));
        }
        "jaccard" => {
            if a.is_empty() || b.is_empty() {
                return None;
            }
            let left: BTreeSet<_> = a.iter().collect();
            let right: BTreeSet<_> = b.iter().collect();
            left.intersection(&right).count() as f64 / left.union(&right).count() as f64
        }
        _ if a.is_empty() || b.is_empty() => 0.0,
        "jaro_similarity" => strsim::generic_jaro(&a.to_vec(), &b.to_vec()),
        "jaro_winkler_similarity" => winkler(a, b, cutoffs)?,
        _ => return None,
    };
    Some(format!("CAST('{score:?}' AS DOUBLE)"))
}

pub(super) fn similarity(
    name: &str,
    (left, right): (&str, &str),
    nodes: &[Value],
    input: &DatabricksInput,
) -> Option<(String, DuckdbType)> {
    let lhs = texts(&nodes[0], input)?;
    let rhs = texts(&nodes[1], input)?;
    let thresholds = match nodes.get(2) {
        Some(node) => cutoffs(node, input)?,
        None => Vec::new(),
    };
    if lhs.len().checked_mul(rhs.len())? > MAX_PAIRS {
        return None;
    }
    let (ty, spelling) = match name {
        "jaccard" | "jaro_similarity" | "jaro_winkler_similarity" => (DuckdbType::Double, "DOUBLE"),
        _ => (DuckdbType::BIGINT, "BIGINT"),
    };
    let null = format!("CAST(NULL AS {spelling})");
    if lhs.is_empty() || rhs.is_empty() {
        return Some((null, ty));
    }
    let mut sql = format!("CASE {left}");
    for a in lhs {
        sql.push_str(&format!(" WHEN {} THEN CASE {right}", string_literal(a)));
        for b in &rhs {
            let score = distance(name, a.as_bytes(), b.as_bytes(), &thresholds)?;
            sql.push_str(&format!(" WHEN {} THEN {score}", string_literal(b)));
        }
        sql.push_str(&format!(" ELSE {null} END"));
    }
    Some((format!("{sql} END"), ty))
}
