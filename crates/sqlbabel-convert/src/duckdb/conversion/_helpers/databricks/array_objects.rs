//! Objects the reader builds from pairs, ARRAYS_TO_OBJECT of two JSON arrays and constant keys with kept NULL values, as Databricks maps of VARIANT values.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::json_arrays_object::json_arrays_object;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::ip_addresses::raise_of;
use crate::duckdb::conversion::_helpers::databricks::json_containers::{checked, checked_integer};
use crate::duckdb::conversion::_helpers::databricks::json_types::{site, supported};
use crate::duckdb::conversion::_helpers::databricks::moments::formula;
use crate::duckdb::conversion::_helpers::databricks::spatial_cells::unify;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variant_objects::{
    kept_object_formula, key_count_formula,
};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// The placeholders the reader's formula is matched against: both arrays, then its unequal-length, non-text-key and non-array raises.
const SLOTS: [&str; 5] = [
    "pair_keys",
    "pair_values",
    "pair_unequal",
    "pair_invalid",
    "pair_unsupported",
];
/// What the reader raises for arrays of different lengths.
const UNEQUAL: &str = "Key array and value array had unequal lengths in ARRAYS_TO_OBJECT";
/// What the reader raises for a key that is not text.
const INVALID: &str = "Key supplied for ARRAYS_TO_OBJECT does not have string type";
/// The placeholder for the object OBJECT_KEYS reads.
const OBJECT: &str = "pair_object";
/// What the reader raises when OBJECT_KEYS reads a value that is not an object.
const NOT_OBJECT: &str = "Failed to cast variant value to OBJECT";
/// The most pairs an object of constant keys is matched with.
const MAX_PAIRS: usize = 8;
/// The placeholder for an operand's array or element.
const ITEM: &str = "pair_item";
/// What the reader raises when either operand is not an array.
const UNSUPPORTED: &str = "Expected two arrays";

fn invalid() -> Refusal {
    outside(
        "arrays_to_object",
        "expected ARRAYS_TO_OBJECT of constructed arrays or checked JSON of closed text".to_owned(),
    )
}

/// The keys, values and raises of the reader ARRAYS_TO_OBJECT formula `node` is, if it is one.
fn paired(node: &Value) -> Result<Option<Vec<Value>>, Refusal> {
    if !node.to_string().contains(UNEQUAL) {
        return Ok(None);
    }
    let slots = SLOTS
        .map(formula)
        .into_iter()
        .collect::<Result<Vec<Value>, Refusal>>()?;
    let [keys, values, unequal, wrong_key, unsupported] = SLOTS;
    let template = formula(&json_arrays_object(
        (keys, values),
        (unequal, wrong_key, unsupported),
    ))?;
    let bound = unify((&template, node), &slots, vec![None; slots.len()]);
    Ok(bound.and_then(|operands| operands.into_iter().collect()))
}

/// Whether `node` is a reader ARRAYS_TO_OBJECT or object of constant keys, whose object this writer spells as the VARIANT output wrapper writes it.
pub(super) fn canonical(node: &Value) -> Result<bool, Refusal> {
    Ok(paired(node)?.is_some() || kept_pairs(node)?.is_some())
}

/// A JSON value the reader builds from a scalar as a Databricks VARIANT: text, a whole NUMBER read as JSON, or the checked JSON of a whole NUMBER's text.
fn variant_leaf(
    leaf: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let slot = [formula(ITEM)?];
    for (template, text) in [
        (format!("to_json({ITEM})"), true),
        (format!("json(CAST({ITEM} AS VARCHAR))"), false),
    ] {
        let Some(bound) = unify((&formula(&template)?, leaf), &slot, vec![None]) else {
            continue;
        };
        let value = bound[0].as_ref().ok_or_else(invalid)?;
        return match (expression(value, input, log)?, text) {
            ((sql, DuckdbType::Varchar), true)
            | ((sql, DuckdbType::Decimal { scale: 0, .. }), false) => {
                Ok(format!("CAST({sql} AS VARIANT)"))
            }
            _ => Err(invalid()),
        };
    }
    match checked_integer(leaf, input, log)? {
        Some(digits) => Ok(format!("parse_json({digits})")),
        None => Err(invalid()),
    }
}

/// One ARRAY_CONSTRUCT element, a JSON value cast to JSON, as a Databricks VARIANT.
fn element(item: &Value, input: &DatabricksInput, log: &ProvenanceLog) -> Result<String, Refusal> {
    let template = formula(&format!("CAST({ITEM} AS JSON)"))?;
    let bound = unify((&template, item), &[formula(ITEM)?], vec![None]).ok_or_else(invalid)?;
    variant_leaf(bound[0].as_ref().ok_or_else(invalid)?, input, log)
}

/// An operand as a Databricks `ARRAY<VARIANT>` and when it is SQL NULL: an ARRAY_CONSTRUCT, or the checked JSON of a closed text column whose values Databricks parses to the same JSON.
fn array_operand(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, String), Refusal> {
    let slot = [formula(ITEM)?];
    if let Some(bound) = unify(
        (&formula(&format!("CAST(to_json({ITEM}) AS JSON)"))?, node),
        &slot,
        vec![None],
    ) {
        let items = bound[0].as_ref().ok_or_else(invalid)?["array"]["expressions"]
            .as_array()
            .ok_or_else(invalid)?;
        let elements = items
            .iter()
            .map(|item| element(item, input, log))
            .collect::<Result<Vec<String>, Refusal>>()?;
        return Ok((
            format!("array({})", elements.join(", ")),
            "false".to_owned(),
        ));
    }
    let tag = site(node).ok_or_else(invalid)?;
    let template = formula(&checked(tag, ITEM))?;
    let bound = unify((&template, node), &slot, vec![None]).ok_or_else(invalid)?;
    let column = bound[0]
        .as_ref()
        .and_then(|v| v.get("column"))
        .ok_or_else(invalid)?;
    let (name, ty) = bound_column(column, input)?;
    let values = input
        .text_values
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, values)| values)
        .ok_or_else(invalid)?;
    if ty != DuckdbType::Varchar || !values.iter().all(|v| supported(v, false)) {
        return Err(invalid());
    }
    Ok((
        format!("try_variant_get(parse_json(`{name}`), '$', 'ARRAY<VARIANT>')"),
        format!("`{name}` IS NULL"),
    ))
}

/// A reader ARRAYS_TO_OBJECT as Databricks's sorted map of the non-null keys' pairs, raising as the reader does.
pub(super) fn arrays_object(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(found) = paired(node)? else {
        return Ok(None);
    };
    let [keys, values, unequal, wrong_key, _] = found.as_slice() else {
        return Err(invalid());
    };
    let (keys, keys_missing) = array_operand(keys, input, log)?;
    let (values, values_missing) = array_operand(values, input, log)?;
    let unequal = string_literal(&raise_of(unequal, UNEQUAL).ok_or_else(invalid)?);
    let wrong_key = string_literal(&raise_of(wrong_key, INVALID).ok_or_else(invalid)?);
    let unsupported = string_literal(UNSUPPORTED);
    let arrays = format!(
        "named_struct('missing', {keys_missing} OR {values_missing}, 'keys', {keys}, 'values', {values})"
    );
    let pairs = "zip_with(pair_arrays.keys, pair_arrays.values, (pair_key, pair_value) -> named_struct('key', pair_key, 'value', pair_value))";
    let entries = format!(
        "TRANSFORM(FILTER({pairs}, pair -> pair.key IS NOT NULL AND NOT is_variant_null(pair.key)), \
         pair -> named_struct('key', CASE WHEN schema_of_variant(pair.key) = 'STRING' THEN CAST(pair.key AS STRING) \
         ELSE CAST(RAISE_ERROR({wrong_key}) AS STRING) END, 'value', pair.value))"
    );
    let sorted = format!(
        "array_sort({entries}, (left_pair, right_pair) -> CASE WHEN left_pair.key < right_pair.key THEN -1 \
         WHEN left_pair.key > right_pair.key THEN 1 ELSE 0 END)"
    );
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY({arrays}), pair_arrays -> CASE WHEN pair_arrays.missing THEN NULL \
             WHEN pair_arrays.keys IS NULL OR pair_arrays.values IS NULL THEN CAST(RAISE_ERROR({unsupported}) AS STRING) \
             WHEN size(pair_arrays.keys) <> size(pair_arrays.values) THEN CAST(RAISE_ERROR({unequal}) AS STRING) \
             ELSE to_json(map_from_entries({sorted})) END)[0]"
        ),
        DuckdbType::Json,
    )))
}

/// `tree` with each raise message ending in `suffix` replaced by `actual`, whose tag hashes SQL the template does not hold.
fn retagged(tree: &mut Value, suffix: &str, actual: &str) {
    match tree {
        Value::Array(items) => items.iter_mut().for_each(|x| retagged(x, suffix, actual)),
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|x| retagged(x, suffix, actual)),
        Value::String(s) if s.ends_with(suffix) && s.contains('#') => *s = actual.to_owned(),
        _ => {}
    }
}

/// The reader's ARRAY_SIZE of OBJECT_KEYS of an object built from pairs as the count of Databricks's keys.
pub(super) fn key_count(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(actual) = raise_of(node, NOT_OBJECT) else {
        return Ok(None);
    };
    let mut template = formula(&key_count_formula(OBJECT))?;
    retagged(&mut template, NOT_OBJECT, &actual);
    let Some(bound) = unify((&template, node), &[formula(OBJECT)?], vec![None]) else {
        return Ok(None);
    };
    let Some(object) = bound[0].as_ref() else {
        return Ok(None);
    };
    let Some((sql, _)) = arrays_object(object, input, log)?.or(kept_object(object, input, log)?)
    else {
        return Ok(None);
    };
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY({sql}), pair_object -> CAST(size(json_object_keys(pair_object)) AS DECIMAL(9,0)))[0]"
        ),
        DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        },
    )))
}

/// The keys and values of the reader's object of constant keys with NULL values kept, `node`, if it is one.
fn kept_pairs(node: &Value) -> Result<Option<Vec<(Value, Value)>>, Refusal> {
    let text = node.to_string();
    if !text.contains("map_from_entries") || !text.contains("coalesce") {
        return Ok(None);
    }
    for count in 1..=MAX_PAIRS {
        let names: Vec<(String, String)> = (0..count)
            .map(|i| (format!("pair_key_{i}"), format!("pair_value_{i}")))
            .collect();
        let slots = names
            .iter()
            .flat_map(|(key, value)| [formula(key), formula(value)])
            .collect::<Result<Vec<Value>, Refusal>>()?;
        let template = formula(&kept_object_formula(&names))?;
        let Some(bound) = unify((&template, node), &slots, vec![None; slots.len()]) else {
            continue;
        };
        let Some(operands) = bound.into_iter().collect::<Option<Vec<Value>>>() else {
            return Ok(None);
        };
        let mut pairs: Vec<(Value, Value)> = Vec::with_capacity(count);
        for pair in operands.chunks(2) {
            pairs.push((pair[0].clone(), pair[1].clone()));
        }
        return Ok(Some(pairs));
    }
    Ok(None)
}

/// A reader object of distinct constant text keys with NULL values kept, as a Databricks map in Snowflake's key order.
pub(super) fn kept_object(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(pairs) = kept_pairs(node)? else {
        return Ok(None);
    };
    let mut entries: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    for (key, value) in &pairs {
        let key = literal(key)?.to_owned();
        if entries.iter().any(|(seen, _)| *seen == key) {
            return Err(invalid());
        }
        entries.push((key, variant_leaf(value, input, log)?));
    }
    entries.sort_unstable_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let map = entries
        .iter()
        .map(|(key, value)| format!("{}, {value}", string_literal(key)))
        .collect::<Vec<_>>();
    Ok(Some((
        format!("to_json(MAP({}))", map.join(", ")),
        DuckdbType::Json,
    )))
}

/// A reader raise cast to JSON, as an object built from pairs raises when every value is an untyped NULL.
pub(super) fn raised_json(node: &Value) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(to) = node["cast"].get("to") else {
        return Ok(None);
    };
    if !target_type(to).is_ok_and(|ty| ty == DuckdbType::Json) {
        return Ok(None);
    }
    let Some(message) = guard_failure(&node["cast"]["this"])? else {
        return Ok(None);
    };
    Ok(Some((
        format!(
            "CAST(RAISE_ERROR({}) AS STRING)",
            string_literal(literal(message)?)
        ),
        DuckdbType::Json,
    )))
}
