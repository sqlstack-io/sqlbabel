//! Validate H3 and geohash encodings before reading cell properties.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::{GEOHASH_DIGITS, LEVEL, PENTAGON_BASE};
use sqlbabel_blocks::spatial::main::cell_index::cell_index;
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::geohash::geohash;
use sqlbabel_blocks::spatial::main::geohash_axis::geohash_axis;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

const HASH_DIGITS: u64 = 20;

fn hash_precision(node: &Value) -> Option<u64> {
    if let Some(call) = node.get("function")
        && call["name"]
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case("left"))
    {
        let Ok(n) = call["args"][1]["literal"]["value"].as_str()?.parse::<u64>() else {
            return None;
        };
        return (1..=HASH_DIGITS).contains(&n).then_some(n);
    }
    match node {
        Value::Array(items) => items.iter().find_map(hash_precision),
        Value::Object(fields) => fields.values().find_map(hash_precision),
        _ => None,
    }
}

/// The two axes have at most 50 bits each, so their midpoints fit exactly in DOUBLE.
pub(super) fn geohash_point(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let Some(column) = args[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let message = "Outside the supported derived shape domain";
    let guard = raised(message);
    let body = &args[1]["lambda"]["body"]["case"];
    if !matches_formula(&body["else_"], &guard)? {
        return Ok(None);
    }
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Ok(None);
    };
    let source = qualified(column)?;
    let error = format!("RAISE_ERROR('{message}')");
    let Some(precision) = hash_precision(body) else {
        return Ok(None);
    };
    for (start, span) in [(1, 360), (2, 180), (0, 0)] {
        for offset in ["0.5", "0", "1"] {
            let (value, missing, target) = if start == 0 {
                (
                    "1.0::DOUBLE".to_owned(),
                    "1",
                    "CAST(1 AS DOUBLE)".to_owned(),
                )
            } else {
                let length = if precision == HASH_DIGITS {
                    "LENGTH(h)".to_owned()
                } else {
                    format!("LEAST(LENGTH(h), {precision})")
                };
                let bits = format!(
                    "CONCAT_WS('', TRANSFORM(SEQUENCE(1, {length}), i -> LPAD(BIN(INSTR('{GEOHASH_DIGITS}', SUBSTR(h, i, 1)) - 1), 5, '0')))"
                );
                let axis = format!(
                    "CONCAT_WS('', TRANSFORM(SEQUENCE({start}, LENGTH(bits), 2), j -> SUBSTR(bits, j, 1)))"
                );
                let target = format!(
                    "TRANSFORM(ARRAY({bits}), bits -> TRANSFORM(ARRAY({axis}), axis -> {span} * ((CAST(CONV(axis, 2, 10) AS DOUBLE) + {offset}) / POW(2, LENGTH(axis)) - 0.5))[0])[0]"
                );
                (geohash_axis(start, span, offset), guard.as_str(), target)
            };
            for (null, absent) in [
                ("NULL", "NULL"),
                (missing, if start == 0 { "1" } else { &error }),
            ] {
                if matches_formula(node, &geohash(&source, precision, &value, (null, &guard)))? {
                    let _rule = log.rule(LIST_RULE);
                    return Ok(Some((
                        format!(
                            "TRANSFORM(ARRAY(`{key}`), h -> CASE WHEN h IS NULL THEN {absent} WHEN LENGTH(h) BETWEEN 1 AND 20 AND NOT (h RLIKE '[^0-9bcdefghjkmnpqrstuvwxyz]') THEN {target} ELSE {error} END)[0]"
                        ),
                        DuckdbType::Double,
                    )));
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn cell_reader(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    use DuckdbType::{Boolean, Decimal, Varchar};
    let outer = &node["subscript"]["this"]["function"]["args"];
    let inner = &outer[0]["array"]["expressions"][0]["subscript"]["this"]["function"]["args"];
    let Some(column) = inner[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let branches = &inner[1]["lambda"]["body"]["case"]["whens"];
    if branches.is_null() {
        return Ok(None);
    }
    let _rule = log.rule(LIST_RULE);
    let (key, ty) = bound_column(column, input)?;
    let key = format!("`{key}`");
    let (overflow, index) = match ty {
        Decimal { scale: 0, .. } => {
            let Some(error) = guard_failure(&branches[0][1])? else {
                return Ok(None);
            };
            let message = literal(error)?;
            (
                Some(raised(message)),
                format!(
                    "CASE WHEN {key} IS NOT NULL AND TRY_CAST({key} AS BIGINT) IS NULL THEN RAISE_ERROR({}) ELSE TRY_CAST({key} AS BIGINT) END",
                    string_literal(message)
                ),
            )
        }
        Varchar => (
            None,
            format!(
                "CASE WHEN {key} IS NULL THEN NULL WHEN LENGTH({key}) < 15 THEN 0L WHEN LENGTH({key}) = 15 AND {key} RLIKE '^[0-9a-fA-F]{{15}}$' THEN CAST(CONV({key}, 16, 10) AS BIGINT) ELSE RAISE_ERROR('Expected a canonical H3 cell spelling') END"
            ),
        ),
        _ => return Ok(None),
    };
    let source = cell_index(&qualified(column)?, overflow.as_deref());
    if matches_formula(node, &decoded(&source, &valid()))? {
        return Ok(Some((
            format!("TRANSFORM(ARRAY({index}), c -> H3_ISVALID(c))[0]"),
            Boolean,
        )));
    }
    let resolution = format!("{LEVEL}::DECIMAL(2,0)");
    let pentagon = format!("{PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]')");
    let readers = [
        (
            resolution.as_str(),
            "CAST(H3_RESOLUTION(c) AS DECIMAL(2,0))",
            Decimal {
                precision: 2,
                scale: 0,
            },
        ),
        (pentagon.as_str(), "H3_ISPENTAGON(c)", Boolean),
        ("lower(hex(c))", "LOWER(HEX(c))", Varchar),
        (
            "c::DECIMAL(18,0)",
            "CAST(c AS DECIMAL(18,0))",
            Decimal {
                precision: 18,
                scale: 0,
            },
        ),
    ];
    let guard = raised("Expected a valid H3 cell");
    for (value, target, result) in readers {
        let body = format!("CASE WHEN {} THEN {value} ELSE {guard} END", valid());
        if matches_formula(node, &decoded(&source, &body))? {
            return Ok(Some((
                format!(
                    "TRANSFORM(ARRAY({index}), c -> CASE WHEN c IS NULL THEN NULL WHEN H3_ISVALID(c) THEN {target} ELSE RAISE_ERROR('Expected a valid H3 cell') END)[0]"
                ),
                result,
            )));
        }
    }
    Ok(None)
}
