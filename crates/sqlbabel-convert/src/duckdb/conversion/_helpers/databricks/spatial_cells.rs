//! Whether a literal geohash cell contains a point, with the cell's bounds read per literal.

use serde_json::Value;
use sqlbabel_blocks::spatial::constants::GEOHASH_DIGITS;
use sqlbabel_blocks::spatial_reads::main::{
    cell_contains::cell_contains, geohash_cell::geohash_cell,
};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, normalized};
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};
use sqlbabel_blocks::steps::main::same::same;

/// The placeholders the reader's formula is matched against: hash, precision, longitude, latitude.
const SLOTS: [&str; 4] = [
    "contains_hash",
    "contains_precision",
    "contains_x",
    "contains_y",
];
/// The containment a wrapping expression sees, bound as a Databricks lambda parameter.
const VALUE: &str = "contains_value";
const CELL_GUARD: &str = "Expected a lowercase geohash cell of at most ten characters";
const EDGE_GUARD: &str = "Geohash point near a cell edge or pole";
const MAX_CELL: usize = 10;
const MAX_HASH: usize = 20;
const BITS_PER_DIGIT: u32 = 5;
/// The latitude of a pole, where the reader refuses a cell.
const POLE: f64 = 90.0;
/// Source positions, which matching ignores.
const SPAN: &str = "span";

/// `bound` extended so `tree` is `template` with each slot standing for one consistent subtree.
pub(super) fn unify(
    (template, tree): (&Value, &Value),
    slots: &[Value],
    mut bound: Vec<Option<Value>>,
) -> Option<Vec<Option<Value>>> {
    if let Some(i) = slots.iter().position(|slot| same(template, slot)) {
        match &bound[i] {
            Some(value) if !same(value, tree) => return None,
            Some(_) => {}
            None => bound[i] = Some(tree.clone()),
        }
        return Some(bound);
    }
    match (template, tree) {
        (Value::Object(x), Value::Object(y)) => {
            if x.len() != y.len() {
                return None;
            }
            for (key, value) in x {
                let other = y.get(key)?;
                if key != SPAN {
                    bound = unify((value, other), slots, bound)?;
                }
            }
            Some(bound)
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return None;
            }
            for (value, other) in x.iter().zip(y) {
                bound = unify((value, other), slots, bound)?;
            }
            Some(bound)
        }
        _ => (template == tree).then_some(bound),
    }
}

/// A JSON pointer to the reader's containment in `tree`, with the subtree bound to each slot.
fn find(
    tree: &Value,
    path: &str,
    template: &Value,
    slots: &[Value],
) -> Option<(String, Vec<Value>)> {
    if let Some(bound) = unify((template, tree), slots, vec![None; slots.len()]) {
        return Some((
            path.to_owned(),
            bound.into_iter().collect::<Option<Vec<Value>>>()?,
        ));
    }
    match tree {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| find(item, &format!("{path}/{i}"), template, slots)),
        Value::Object(fields) => fields
            .iter()
            .find_map(|(key, value)| find(value, &format!("{path}/{key}"), template, slots)),
        _ => None,
    }
}

/// Whether `tree` holds the geohash alphabet, which every cell decode spells out.
fn mentions(tree: &Value) -> bool {
    match tree {
        Value::String(s) => s == GEOHASH_DIGITS,
        Value::Array(items) => items.iter().any(mentions),
        Value::Object(fields) => fields.values().any(mentions),
        _ => false,
    }
}

/// The cell's longitude and latitude bounds; each is a dyadic fraction, so exact in a double.
fn bounds(cell: &str) -> Option<[f64; 4]> {
    let mut axes = [(0_u64, 0_u32), (0, 0)];
    let mut index = 0_usize;
    for c in cell.chars() {
        let digit = GEOHASH_DIGITS.find(c)?;
        for shift in (0..BITS_PER_DIGIT).rev() {
            let (value, count) = &mut axes[index % 2];
            *value = (*value << 1) | ((digit as u64 >> shift) & 1);
            *count += 1;
            index += 1;
        }
    }
    let edge = |(value, count): (u64, u32), span: f64, offset: u64| {
        span * ((value + offset) as f64 / f64::from(2_u32).powi(count as i32) - 0.5)
    };
    Some([
        edge(axes[0], 360.0, 0),
        edge(axes[0], 360.0, 1),
        edge(axes[1], 180.0, 0),
        edge(axes[1], 180.0, 1),
    ])
}

/// The reader's containment test for one literal cell, in Databricks SQL over its exact bounds.
fn contained(hash: &str, precision: usize, (x, y): (&str, &str)) -> String {
    let raise =
        |message: &str| format!("CAST(RAISE_ERROR({}) AS BOOLEAN)", string_literal(message));
    let valid = (1..=MAX_HASH).contains(&hash.len())
        && hash.chars().all(|c| GEOHASH_DIGITS.contains(c))
        && hash.len().min(precision) <= MAX_CELL;
    let Some([w, e, s, n]) = valid
        .then(|| bounds(&hash[..hash.len().min(precision)]))
        .flatten()
    else {
        return raise(CELL_GUARD);
    };
    let edge = raise(EDGE_GUARD);
    if s <= -POLE || n >= POLE {
        return edge;
    }
    let (w, e, s, n) = (
        format!("{w:?}D"),
        format!("{e:?}D"),
        format!("{s:?}D"),
        format!("{n:?}D"),
    );
    let c = format!("COS(RADIANS({e} - {w}) / 2)");
    let bulge = |b: &str| format!("DEGREES(ATAN(TAN(RADIANS({b})) / {c}))");
    format!(
        "CASE WHEN {x} < {w} - 1e-8 OR {x} > {e} + 1e-8 THEN FALSE WHEN {x} <= {w} + 1e-8 OR {x} >= {e} - 1e-8 THEN {edge} \
         WHEN {y} BETWEEN GREATEST({s}, {}) + 1e-8 AND LEAST({n}, {}) - 1e-8 THEN TRUE \
         WHEN {y} < LEAST({s}, {}) - 1e-8 OR {y} > GREATEST({n}, {}) + 1e-8 THEN FALSE ELSE {edge} END",
        bulge(&s),
        bulge(&n),
        bulge(&s),
        bulge(&n)
    )
}

/// Reads ST_CONTAINS of a literal geohash cell and a literal point, inside whatever reads the result.
pub(super) fn cell_containment(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if !mentions(node) {
        return Ok(None);
    }
    let [hash, precision, x, y] = SLOTS;
    let template = formula(&cell_contains(&geohash_cell(hash, precision), x, y))?;
    let slots = SLOTS
        .map(formula)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let tree = normalized(node);
    let Some((path, bound)) = find(&tree, "", &template, &slots) else {
        return Ok(None);
    };
    let [column, size, x, y] = bound.as_slice() else {
        return Err(invalid());
    };
    let Some(text) = size["literal"]["value"].as_str() else {
        return Err(invalid());
    };
    let Ok(precision) = text.parse::<usize>() else {
        return Err(invalid());
    };
    let column = column.get("column").ok_or_else(invalid)?;
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Err(invalid());
    };
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| k == &key)
        .ok_or_else(invalid)?;
    let (x, y) = (expression(x, input, log)?.0, expression(y, input, log)?.0);
    let mut distinct: Vec<&String> = values.iter().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let cases: String = distinct
        .into_iter()
        .map(|v| {
            format!(
                " WHEN {} THEN {}",
                string_literal(v),
                contained(v, precision, (&x, &y))
            )
        })
        .collect();
    let present = if cases.is_empty() {
        "CAST(NULL AS BOOLEAN)".to_owned()
    } else {
        format!("CASE `{key}`{cases} END")
    };
    let value = format!("CASE WHEN `{key}` IS NULL THEN CAST(NULL AS BOOLEAN) ELSE {present} END");
    if path.is_empty() {
        return Ok(Some((value, DuckdbType::Boolean)));
    }
    let mut outer = tree.clone();
    *outer.pointer_mut(&path).ok_or_else(invalid)? = formula(VALUE)?;
    let mut local = input.clone();
    local.columns.push((VALUE.to_owned(), DuckdbType::Boolean));
    let (sql, read) = expression(&outer, &local, log)?;
    Ok(Some((
        format!("TRANSFORM(ARRAY({value}), {VALUE} -> {sql})[0]"),
        read,
    )))
}
