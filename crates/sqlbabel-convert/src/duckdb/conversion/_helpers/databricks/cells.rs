//! Validate H3 and geohash encodings before reading cell properties.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::{GEOHASH_DIGITS, LEVEL, PENTAGON_BASE};
use sqlbabel_blocks::spatial::main::cell_index::cell_index;
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::geohash::geohash;
use sqlbabel_blocks::spatial::main::geohash_axis::geohash_axis;
use sqlbabel_blocks::spatial::main::h3_ancestor::h3_ancestor;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::constants::{
    H3_CELL_TO_BOUNDARY_WKT, H3_CELL_TO_LNG, STRING_SPLIT, VERTEX_SEPARATOR,
};

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::constants::{LIST_RULE, QUOTIENT_SITE_DIGITS};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

const HASH_DIGITS: u64 = 20;
const H3_MAX_LEVEL: u64 = 15;
/// Literal parent targets tried; every target above the finest level raises.
const MAX_PARENT_TARGET: u64 = 31;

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

/// Native H3 calls with a Databricks counterpart over the same domain, wrapping longitudes and guarding cells.
pub(super) fn h3_call(name: &str, args: &[(String, DuckdbType)]) -> Option<(String, DuckdbType)> {
    use DuckdbType::{Boolean, Double, Unsigned, Varchar};
    let level = |cell: &str| format!("CAST(SHIFTRIGHT({cell}, 52) & 15 AS INT)");
    let located = |function: &str, (lat, lng, res): (&str, &str, &str)| {
        format!(
            "CASE WHEN ABS({lat}) > 90 THEN RAISE_ERROR('Outside the supported H3 coordinate domain') ELSE {function}(CASE WHEN ABS({lng}) > 180 THEN {lng} - 360 * ROUND({lng} / 360) ELSE {lng} END, {lat}, {res}) END"
        )
    };
    Some(match (name, args) {
        ("h3_is_valid_cell", [(cell, DuckdbType::BIGINT)]) => {
            (format!("H3_ISVALID({cell})"), Boolean)
        }
        ("h3_get_resolution", [(cell, DuckdbType::BIGINT)]) => (level(cell), DuckdbType::INTEGER),
        ("h3_latlng_to_cell", [(lat, Double), (lng, Double), (res, DuckdbType::INTEGER)]) => (
            located("H3_LONGLATASH3", (lat, lng, res)),
            Unsigned { bits: 64 },
        ),
        (
            "h3_latlng_to_cell_string",
            [(lat, Double), (lng, Double), (res, DuckdbType::INTEGER)],
        ) => (located("H3_LONGLATASH3STRING", (lat, lng, res)), Varchar),
        ("h3_cell_to_lng" | "h3_cell_to_lat", [(cell, DuckdbType::BIGINT)]) => {
            let axis = if name == H3_CELL_TO_LNG { 1 } else { 2 };
            (
                format!(
                    "CAST(REGEXP_EXTRACT(H3_CENTERASWKT({cell}), '^POINT[(]([^ ]+) ([^)]+)[)]', {axis}) AS DOUBLE)"
                ),
                Double,
            )
        }
        ("h3_grid_distance", [(a, DuckdbType::BIGINT), (b, DuckdbType::BIGINT)]) => {
            (format!("H3_TRY_DISTANCE({a}, {b})"), DuckdbType::BIGINT)
        }
        _ => return None,
    })
}

/// The cell whose boundary vertices `len(string_split(h3_cell_to_boundary_wkt(cell), ','))` counts.
pub(super) fn h3_vertices<'a>(name: &str, raw: &'a [Value]) -> Option<&'a Value> {
    let ("len", [split]) = (name, raw) else {
        return None;
    };
    let split = split.get("function")?;
    let [inner, separator] = split["args"].as_array()?.as_slice() else {
        return None;
    };
    let boundary = inner.get("function")?;
    let [cell] = boundary["args"].as_array()?.as_slice() else {
        return None;
    };
    (split["name"].as_str()?.eq_ignore_ascii_case(STRING_SPLIT)
        && separator["literal"]["value"].as_str()? == VERTEX_SEPARATOR
        && boundary["name"]
            .as_str()?
            .eq_ignore_ascii_case(H3_CELL_TO_BOUNDARY_WKT))
    .then_some(cell)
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

/// The reader's formula that decodes a cell index from a column, and its Databricks spelling.
pub(super) fn cell_decoder(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, String)>, Refusal> {
    use DuckdbType::{Decimal, Varchar};
    let inner = &node["subscript"]["this"]["function"]["args"];
    let Some(column) = inner[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let branches = &inner[1]["lambda"]["body"]["case"]["whens"];
    if branches.is_null() {
        return Ok(None);
    }
    let Ok((key, ty)) = bound_column(column, input) else {
        return Ok(None);
    };
    let _rule = log.rule(LIST_RULE);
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
    Ok(Some((
        cell_index(&qualified(column)?, overflow.as_deref()),
        index,
    )))
}

/// A cell index the reader decoded from an integer or a canonical spelling, as a BIGINT.
pub(super) fn cell_index_reader(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some((source, index)) = cell_decoder(node, input, log)? else {
        return Ok(None);
    };
    Ok(matches_formula(node, &source)?.then_some((index, DuckdbType::BIGINT)))
}

pub(super) fn cell_reader(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    use DuckdbType::{Boolean, Decimal, Varchar};
    let outer = &node["subscript"]["this"]["function"]["args"];
    let Some((source, index)) = cell_decoder(&outer[0]["array"]["expressions"][0], input, log)?
    else {
        return Ok(None);
    };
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
    let Some(message) = resolution_message(node) else {
        return Ok(None);
    };
    for target in 0..=MAX_PARENT_TARGET {
        let level = target.min(H3_MAX_LEVEL);
        let parent = h3_ancestor("c", &level.to_string());
        for (value, call, result) in [
            (
                format!("{parent}::DECIMAL(18,0)"),
                format!("CAST(H3_TOPARENT(c, {level}) AS DECIMAL(18,0))"),
                Decimal {
                    precision: 18,
                    scale: 0,
                },
            ),
            (
                format!("lower(hex({parent}))"),
                format!("LOWER(HEX(H3_TOPARENT(c, {level})))"),
                Varchar,
            ),
        ] {
            let checked = format!(
                "CASE WHEN {target} > {LEVEL} THEN {} ELSE {value} END",
                raised(message)
            );
            let body = format!("CASE WHEN {} THEN {checked} ELSE {guard} END", valid());
            if matches_formula(node, &decoded(&source, &body))? {
                return Ok(Some((
                    format!(
                        "TRANSFORM(ARRAY({index}), c -> CASE WHEN c IS NULL THEN NULL WHEN NOT H3_ISVALID(c) THEN RAISE_ERROR('Expected a valid H3 cell') WHEN {target} > H3_RESOLUTION(c) THEN RAISE_ERROR({}) ELSE {call} END)[0]",
                        string_literal(message)
                    ),
                    result,
                )));
            }
        }
    }
    Ok(None)
}

/// The site-tagged target-resolution raise of the reader's H3 hierarchy read in `node`.
pub(super) fn resolution_message(node: &Value) -> Option<&str> {
    match node {
        Value::Array(items) => items.iter().find_map(resolution_message),
        Value::Object(fields) => fields.values().find_map(resolution_message),
        Value::String(text) => text
            .strip_prefix("sqlbabel:100415#")
            .and_then(|rest| rest.split_at_checked(QUOTIENT_SITE_DIGITS))
            .is_some_and(|(id, rest)| {
                id.bytes().all(|b| b.is_ascii_hexdigit())
                    && rest == ": Invalid H3 target resolution"
            })
            .then_some(text.as_str()),
        _ => None,
    }
}
