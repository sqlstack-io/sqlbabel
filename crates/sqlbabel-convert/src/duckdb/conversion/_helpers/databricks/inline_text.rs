//! Compute DuckDB's character distances and Unicode mappings over closed text inputs.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::text::constants::{CHARACTER_SIMILARITY, SIMILARITY_ALPHABET};
use sqlbabel_blocks::text::main::character_edit_distance::character_edit_distance;
use sqlbabel_blocks::text::main::character_similarity::character_similarity;
use sqlbabel_blocks::text::main::soundex::soundex;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use unicode_segmentation::UnicodeSegmentation;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::{
    CASE_MAPPING_TABLES, CAST_RULE, NORMALIZATION_ADDED, NORMALIZATION_ADDED_THROUGH, TEXT_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const MAX_PAIRS: usize = 256;
const MAX_DISTANCE_BYTES: usize = 128;
pub(super) const DISTANCE_DIGITS: u8 = MAX_DISTANCE_BYTES.ilog10() as u8 + 1;
const PHONETIC_WIDTH: usize = 4;
const WINKLER_THRESHOLD: f64 = 0.7;

pub(super) fn texts<'a>(node: &'a Value, input: &'a DatabricksInput) -> Option<BTreeSet<&'a str>> {
    if let Some(col) = node.get("column") {
        let Ok((key, DuckdbType::Varchar)) = bound_column(col, input) else {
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

pub(super) fn enum_projection(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let outer = node.get("cast");
    let value = outer.map_or(node, |cast| &cast["this"]);
    let (op, arg) = if let Some(call) = value.get("function") {
        if !call["name"]
            .as_str()
            .is_some_and(|s| s.to_ascii_lowercase().starts_with("enum_"))
        {
            return Ok(None);
        }
        match scalar(call)? {
            (name, [arg]) if !matches!(name.as_str(), "enum_range_boundary") => (name, arg),
            (name, [start, arg])
                if matches!(name.as_str(), "enum_range_boundary")
                    && start.get("null").is_some() =>
            {
                (name, arg)
            }
            _ => return Ok(None),
        }
    } else {
        (String::new(), value)
    };
    let cast = &arg["cast"];
    if !matches!(cast["to"]["data_type"].as_str(), Some("enum")) {
        return Ok(None);
    }
    let _rule = log.rule(CAST_RULE);
    let invalid = || {
        outside(
            "cast",
            "ENUM requires known input labels from one ordered dictionary".to_owned(),
        )
    };
    understood(cast, "cast", &["this", "to"])?;
    if let Some(outer) = outer {
        understood(outer, "cast", &["this", "to"])?;
    }
    let labels = cast["to"]["values"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|v| v.as_str().ok_or_else(invalid))
        .collect::<Result<Vec<_>, _>>()?;
    let values = texts(&cast["this"], input).ok_or_else(invalid)?;
    if labels.is_empty()
        || labels.len() > u8::MAX as usize
        || labels.iter().collect::<BTreeSet<_>>().len() != labels.len()
        || !values.iter().all(|s| labels.contains(s))
    {
        return Err(invalid());
    }
    let (sql, _) = expression(&cast["this"], input, log)?;
    let labels: Vec<_> = labels.into_iter().map(string_literal).collect();
    let array = format!("ARRAY({})", labels.join(", "));
    let pos = format!("ARRAY_POSITION({array}, {sql})");
    let to = &node["cast"]["to"];
    let projection = match op.as_str() {
        "enum_code" if matches!(to["data_type"].as_str(), Some("small_int")) => (
            format!("CAST({pos} - 1 AS SMALLINT)"),
            DuckdbType::Signed { bits: 16 },
        ),
        "enum_code" if outer.is_none() => (format!("{pos} - 1"), DuckdbType::Unsigned { bits: 8 }),
        "enum_first" | "enum_last" | "" if matches!(to["data_type"].as_str(), Some("var_char")) => {
            let text = match op.as_str() {
                "enum_first" => labels[0].clone(),
                "enum_last" => labels[labels.len() - 1].clone(),
                _ => sql,
            };
            (text, DuckdbType::Varchar)
        }
        "enum_range" | "enum_range_boundary"
            if matches!(to["data_type"].as_str(), Some("list"))
                && matches!(to["element_type"]["data_type"].as_str(), Some("var_char")) =>
        {
            let list = if matches!(op.as_str(), "enum_range") {
                array
            } else {
                format!(
                    "SLICE({array}, 1, CAST(COALESCE({pos}, {}) AS INT))",
                    labels.len()
                )
            };
            (list, DuckdbType::list_of(DuckdbType::Varchar))
        }
        _ => return Ok(None),
    };
    Ok(Some(projection))
}

fn transform_item(node: &Value) -> &Value {
    &node["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]
}

/// Only the full character recurrence is equivalent to Databricks LEVENSHTEIN.
pub(super) fn character_distance(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let outer = transform_item(node);
    let (pair, limit) = match scalar(&outer["function"]) {
        Ok((op, [distance, limit])) if matches!(op.as_str(), "row") => {
            (transform_item(distance), Some(limit))
        }
        _ => (outer, None),
    };
    let Ok((op, [l, r])) = scalar(&pair["function"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "struct_pack") {
        return Ok(None);
    }
    let left = &l["named_argument"]["value"];
    let right = &r["named_argument"]["value"];
    let mut sources: Vec<String> = Vec::new();
    for arg in [left, right] {
        if !texts(arg, input)
            .is_some_and(|values| values.iter().all(|s| s.len() <= MAX_DISTANCE_BYTES))
        {
            return Ok(None);
        }
        sources.push(if let Some(column) = arg.get("column") {
            qualified(column)?
        } else {
            format!("'{}'", literal(arg)?.replace('\'', "''"))
        });
    }
    let distance = character_edit_distance(&sources[0], &sources[1], &ProvenanceLog::default());
    let expected = if let Some(limit) = limit {
        let Some(column) = limit.get("column") else {
            return Ok(None);
        };
        let maximum = qualified(column)?;
        format!(
            "list_transform([row({distance}, {maximum})], lambda p: CASE WHEN p[1] IS NOT NULL AND p[2] IS NOT NULL THEN least(p[1], greatest(0, p[2])) END)[1]"
        )
    } else {
        distance
    };
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let _rule = log.rule(TEXT_RULE);
    let (a, _) = expression(left, input, log)?;
    let (b, _) = expression(right, input, log)?;
    let sql = format!("LEVENSHTEIN({a}, {b})");
    if let Some(limit) = limit {
        let (m, ty) = expression(limit, input, log)?;
        if !matches!(
            ty,
            DuckdbType::Decimal { scale: 0, .. } | DuckdbType::Signed { .. }
        ) {
            return Ok(None);
        }
        return Ok(Some(format!(
            "CASE WHEN {a} IS NOT NULL AND {b} IS NOT NULL AND {m} IS NOT NULL THEN LEAST({sql}, GREATEST(0, {m})) END"
        )));
    }
    Ok(Some(sql))
}

pub(super) fn folded_similarity(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let args = &transform_item(node)["function"]["args"];
    let left = &args[0]["named_argument"]["value"];
    let right = &args[1]["named_argument"]["value"];
    let (Some(a), Some(b)) = (left.get("column"), right.get("column")) else {
        return Ok(None);
    };
    let formula = character_similarity(&qualified(a)?, &qualified(b)?, &ProvenanceLog::default());
    let (expected, ids) = identify_raises(&formula);
    let [id] = ids.as_slice() else {
        return Ok(None);
    };
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let _rule = log.rule(TEXT_RULE);
    let (x, _) = expression(left, input, log)?;
    let (y, _) = expression(right, input, log)?;
    let Some((score, ty)) = similarity(
        CHARACTER_SIMILARITY,
        (&x, &y),
        &[left.clone(), right.clone()],
        input,
    ) else {
        return Ok(None);
    };
    Ok(Some((
        format!(
            "CASE WHEN {x} IS NOT NULL AND {y} IS NOT NULL THEN COALESCE({score}, CASE \
             WHEN {x} = '' OR {y} = '' THEN CAST(0 AS DECIMAL(4,0)) \
             WHEN EXISTS(SPLIT(CONCAT({x}, {y}), ''), c -> OCTET_LENGTH(c) > 1 AND \
             INSTR('ÇçÉéËëÑñØøÚúÜüĘęŚśŽžß', c) = 0 AND (LOWER(c) <> c OR UPPER(c) <> c)) \
             THEN RAISE_ERROR('text_similarity#{id}: a cased letter outside the recorded alphabet') \
             WHEN SIZE(ARRAY_DISTINCT(SPLIT(LOWER(CONCAT({x}, {y})), ''))) > {SIMILARITY_ALPHABET} \
             THEN RAISE_ERROR('text_similarity#{id}: texts with more than {SIMILARITY_ALPHABET} distinct characters') \
             ELSE RAISE_ERROR('text_similarity#{id}: pair outside the recorded alphabet') END) END"
        ),
        ty,
    )))
}

/// Match the entire transform before choosing whether the first letter starts a run.
pub(super) fn phonetic_key(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let arg = transform_item(node);
    if arg.get("column").is_none()
        || !args[1]["lambda"]["body"]["case"]["else_"]["function"]["name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("rpad"))
    {
        return Ok(None);
    }
    let source = qualified(&arg["column"])?;
    for variant in ["SOUNDEX", "SOUNDEX_P123"] {
        if matches_formula(node, &soundex(variant, &source))? {
            let _rule = log.rule(TEXT_RULE);
            let (sql, _) = expression(arg, input, log)?;
            return Ok(map_text(variant, &sql, arg, input));
        }
    }
    Ok(None)
}

fn phonetic_code(value: &str, skip_initial: bool) -> Option<String> {
    let mut code = String::new();
    let mut previous = '0';
    for (i, c) in value.chars().enumerate() {
        let letter = c.to_ascii_uppercase();
        let digit = match letter {
            'B' | 'F' | 'P' | 'V' => '1',
            'C' | 'G' | 'J' | 'K' | 'Q' | 'S' | 'X' | 'Z' => '2',
            'D' | 'T' => '3',
            'L' => '4',
            'M' | 'N' => '5',
            'R' => '6',
            'H' | 'W' if i != 0 => continue,
            _ if letter.is_ascii_alphanumeric() => '0',
            _ => return None,
        };
        if i == 0 {
            code.push(letter);
            if skip_initial {
                continue;
            }
        } else if digit != '0' && digit != previous && code.len() < PHONETIC_WIDTH {
            code.push(digit);
        }
        previous = digit;
    }
    Some(format!("{code:0<PHONETIC_WIDTH$}"))
}

pub(super) fn mapped(name: &str, value: &str) -> Option<String> {
    match name {
        "SOUNDEX" => phonetic_code(value, false),
        "SOUNDEX_P123" => phonetic_code(value, true),
        "ilike" if !value.contains('İ') => mapped("lower", value),
        "lower" | "lcase" | "upper" | "ucase"
            if !value.is_ascii()
                && unicode_case_mapping::UNICODE_VERSION != CASE_MAPPING_TABLES =>
        {
            None
        }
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
        "strip_accents" => as_duckdb(value, |text| {
            text.nfd()
                .filter(|c| !is_combining_mark(*c))
                .nfc()
                .collect()
        }),
        "nfc_normalize" => as_duckdb(value, |text| text.nfc().collect()),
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

/// `normalize` of `value` as DuckDB 2.0's Unicode 15.1 tables give it, over the newer tables unicode-normalization may carry: a character Unicode added since is unassigned to DuckDB, a starter that composes with nothing, so it stays as it is and the text on each side of it normalizes alone. Unicode's normalization stability keeps every older character's mapping the same. Tables newer than NORMALIZATION_ADDED covers may hold characters it doesn't list, so non-ASCII text isn't inlined on them.
fn as_duckdb(value: &str, normalize: impl Fn(&str) -> String) -> Option<String> {
    if !value.is_ascii() && unicode_normalization::UNICODE_VERSION > NORMALIZATION_ADDED_THROUGH {
        return None;
    }
    let added = |character: char| {
        NORMALIZATION_ADDED
            .iter()
            .any(|(low, high)| (*low..=*high).contains(&u32::from(character)))
    };
    let mut output = String::new();
    let mut start: usize = 0;
    for (at, character) in value
        .char_indices()
        .filter(|(_, character)| added(*character))
    {
        output.push_str(&normalize(&value[start..at]));
        output.push(character);
        start = at + character.len_utf8();
    }
    Some(output + &normalize(&value[start..]))
}

pub(super) fn map_text(
    name: &str,
    sql: &str,
    arg: &Value,
    input: &DatabricksInput,
) -> Option<String> {
    if matches!(name, "lower" | "upper")
        && let Ok((op, [value, _])) = scalar(&arg["function"])
        && matches!(op.as_str(), "ltrim" | "rtrim" | "trim")
        && texts(value, input)?.iter().all(|s| s.is_ascii())
    {
        return Some(format!("{}({sql})", name.to_ascii_uppercase()));
    }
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
        let Ok((key, DuckdbType::Double)) = bound_column(col, input) else {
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
fn winkler(a: &[char], b: &[char], cutoffs: &[f64]) -> Option<f64> {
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

/// The accepted alphabet has at most 113 distinct characters after folding.
fn folded_score(a: &str, b: &str) -> Option<String> {
    if a.len().max(b.len()) > MAX_DISTANCE_BYTES
        || !a
            .chars()
            .chain(b.chars())
            .all(|c| c.is_ascii() || "ÇçÉéËëÑñØøÚúÜüĘęŚśŽžß".contains(c))
    {
        return None;
    }
    let score = if a.is_empty() || b.is_empty() {
        0.0
    } else {
        strsim::jaro_winkler(&a.to_lowercase(), &b.to_lowercase())
    };
    let percent = (score * 100.0 + 1e-9).floor();
    Some(format!("CAST({percent} AS DECIMAL(4,0))"))
}

/// DuckDB's distance or similarity `name` of two texts, compared by code point as DuckDB 2.0.1 compares them.
fn distance(name: &str, a: &[char], b: &[char], cutoffs: &[f64]) -> Option<String> {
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
        CHARACTER_SIMILARITY => (
            DuckdbType::Decimal {
                precision: 4,
                scale: 0,
            },
            "DECIMAL(4,0)",
        ),
        "jaccard" | "jaro_similarity" | "jaro_winkler_similarity" => (DuckdbType::Double, "DOUBLE"),
        _ => (DuckdbType::BIGINT, "BIGINT"),
    };
    let null = format!("CAST(NULL AS {spelling})");
    if lhs.is_empty() || rhs.is_empty() {
        return Some((null, ty));
    }
    let characters = |text: &str| text.chars().collect::<Vec<char>>();
    let compatible =
        |a: &&str| !a.is_empty() && rhs.iter().any(|b| a.chars().count() == b.chars().count());
    let mixed_lengths = matches!(name, "hamming" | "mismatches") && lhs.iter().any(compatible);
    let mut sql = format!("CASE {left}");
    for a in lhs {
        sql.push_str(&format!(" WHEN {} THEN CASE {right}", string_literal(a)));
        for b in &rhs {
            let score = if name == CHARACTER_SIMILARITY {
                folded_score(a, b)?
            } else if mixed_lengths && (a.is_empty() || a.chars().count() != b.chars().count()) {
                "RAISE_ERROR('Expected equal nonempty character lengths')".to_owned()
            } else {
                distance(name, &characters(a), &characters(b), &thresholds)?
            };
            sql.push_str(&format!(" WHEN {} THEN {score}", string_literal(b)));
        }
        sql.push_str(&format!(" ELSE {null} END"));
    }
    Some((format!("{sql} END"), ty))
}
