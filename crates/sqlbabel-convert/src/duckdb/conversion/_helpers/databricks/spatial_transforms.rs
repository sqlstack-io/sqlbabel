//! Web Mercator reads of literal points and the target reference check, looked up per literal.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial_reads::main::{mercator::mercator, target_srid::target_srid};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, vertices};
use crate::duckdb::conversion::_helpers::databricks::spatial_boxes::shape;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::tagged;
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::constants::MAX_DECIMAL_PRECISION;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};
use sqlbabel_blocks::steps::main::same::same;

const GUARD: &str = "Outside the supported derived shape domain";
const UNSUPPORTED: &str = ": Unsupported target SRID";
/// The read a wrapping expression sees, bound as a Databricks lambda parameter.
const VALUE: &str = "transform_value";
/// The target reference, named while its read is compared with the reader's.
const TARGET: &str = "transform_target";
/// The target reference inside the reader's `row(shape, target)` pair.
const PAIR_TARGET: &str = "/subscript/this/function/args/0/array/expressions/0/function/args/1";
const WEB_MERCATOR: i32 = 3857;
const SRID_READ: &str = "ST_SRID";
const GEOGRAPHIC: i32 = 4326;
const MAX_LONGITUDE: u32 = 180;
const MAX_LATITUDE: u32 = 85;

/// Which read of the transformed shape a projection holds.
enum Read {
    Mercator(&'static str, bool),
    Target(Value),
}

/// A JSON pointer to the reader's transform read in `tree`, with what it reads.
fn find(
    tree: &Value,
    path: &str,
    reads: &[(Value, &'static str, bool)],
) -> Result<Option<(String, Read)>, Refusal> {
    if let Some((_, reader, explicit)) = reads.iter().find(|(read, ..)| same(tree, read)) {
        return Ok(Some((path.to_owned(), Read::Mercator(reader, *explicit))));
    }
    if let Some(target) = tree.pointer(PAIR_TARGET) {
        let mut named = tree.clone();
        *named.pointer_mut(PAIR_TARGET).ok_or_else(invalid)? = formula(TARGET)?;
        if same(
            &named,
            &formula(&target_srid("NULL", TARGET, &raised(GUARD)))?,
        ) {
            return Ok(Some((path.to_owned(), Read::Target(target.clone()))));
        }
    }
    let children: Vec<(String, &Value)> = match tree {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), v)).collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        if let Some(found) = find(child, &format!("{path}/{key}"), reads)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The reader's Mercator value of one literal point, or its domain guard.
fn projected((reader, explicit): (&str, bool), srid: i32, p: &[(i32, i32)], ty: &str) -> String {
    let in_domain = (srid == GEOGRAPHIC || (explicit && srid == 0))
        && matches!(p, [(x, y)] if x.unsigned_abs() <= MAX_LONGITUDE && y.unsigned_abs() <= MAX_LATITUDE);
    match (in_domain, reader, p) {
        (true, "ST_X", [(x, _)]) => format!("6378137 * RADIANS({x})"),
        (true, "ST_Y", [(_, y)]) => format!("6378137 * ASINH(TAN(RADIANS({y})))"),
        (true, _, _) => format!("CAST({WEB_MERCATOR} AS {ty})"),
        (false, ..) => format!("CAST(RAISE_ERROR({}) AS {ty})", string_literal(GUARD)),
    }
}

/// Reads ST_TRANSFORM of a literal geometry column per literal, inside whatever reads the result.
pub(super) fn transformed(
    (node, tree): (&Value, &Value),
    (input, log): (&DatabricksInput, &ProvenanceLog),
    (key, values): (&str, &[String]),
    (geo, id): (bool, i32),
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if geo {
        return Ok(None);
    }
    let mut reads: Vec<(Value, &str, bool)> = Vec::new();
    for explicit in [false, true] {
        for reader in ["ST_X", "ST_Y", "ST_SRID"] {
            let ty = if reader == SRID_READ {
                "DECIMAL(38,0)"
            } else {
                "DOUBLE"
            };
            let value = mercator(reader, explicit, &raised(GUARD)).ok_or_else(invalid)?;
            reads.push((formula(&shape(&value, "NULL", ty))?, reader, explicit));
        }
    }
    let Some((path, read)) = find(tree, "", &reads)? else {
        return Ok(None);
    };
    let column = format!("`{key}`");
    let mut distinct: Vec<&String> = values.iter().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let (sql_type, ty, target) = match &read {
        Read::Mercator("ST_SRID", _) => (
            "DECIMAL(38,0)",
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: 0,
            },
            None,
        ),
        Read::Mercator(..) => ("DOUBLE", DuckdbType::Double, None),
        Read::Target(target) => (
            "STRING",
            DuckdbType::Varchar,
            Some(expression(target, input, log)?.0),
        ),
    };
    let mut cases = String::new();
    for literal in distinct {
        let p = vertices(literal, false)?;
        let value = match (&read, &target) {
            (Read::Mercator(reader, explicit), _) => {
                projected((reader, *explicit), id, &p, sql_type)
            }
            (Read::Target(_), Some(target)) if id == GEOGRAPHIC => {
                let message = tagged(node, UNSUPPORTED).ok_or_else(invalid)?;
                format!(
                    "CASE WHEN {target} BETWEEN 100000 AND 2147483647 THEN CAST(RAISE_ERROR({}) AS STRING) ELSE CAST(RAISE_ERROR({}) AS STRING) END",
                    string_literal(&message),
                    string_literal(GUARD)
                )
            }
            _ => format!("CAST(RAISE_ERROR({}) AS STRING)", string_literal(GUARD)),
        };
        cases.push_str(&format!(" WHEN {} THEN {value}", string_literal(literal)));
    }
    let missing = match &target {
        Some(target) => format!("{column} IS NULL OR {target} IS NULL"),
        None => format!("{column} IS NULL"),
    };
    let present = if cases.is_empty() {
        format!("CAST(NULL AS {sql_type})")
    } else {
        format!("CASE {column}{cases} END")
    };
    let value = format!("CASE WHEN {missing} THEN CAST(NULL AS {sql_type}) ELSE {present} END");
    if path.is_empty() {
        return Ok(Some((value, ty)));
    }
    let mut outer = tree.clone();
    *outer.pointer_mut(&path).ok_or_else(invalid)? = formula(VALUE)?;
    let mut local = input.clone();
    local.columns.push((VALUE.to_owned(), ty));
    let (sql, read_type) = expression(&outer, &local, log)?;
    Ok(Some((
        format!("TRANSFORM(ARRAY({value}), {VALUE} -> {sql})[0]"),
        read_type,
    )))
}
