//! Relations between two detected literal shapes, read back per pair of literals.

use serde_json::Value;
use sqlbabel_blocks::spatial_relations::main::relation::relation as reader_relation;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::moments::{
    formula, matches_formula, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::spatial::normalized;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::{
    AUTO, POINT, POLYGON, decoded, decoder, literal_only, source_column, tagged, validity,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const NAMES: [&str; 4] = ["ST_CONTAINS", "ST_COVERS", "ST_INTERSECTS", "ST_DISJOINT"];
const OPERANDS: [&str; 2] = ["lhs", "rhs"];
const MISMATCH: &str = ": Incompatible SRID";
const TIE: f64 = 1e-12;
const CONTAINS: &str = "ST_CONTAINS";
const DISJOINT: &str = "ST_DISJOINT";
const CORNERS: usize = 4;
const SIDES: usize = 2;

/// How a side was decoded: on the sphere, by format detection, and tolerantly.
struct Kind {
    geographic: bool,
    auto: bool,
    tolerant: bool,
}

enum Answer {
    Holds(bool),
    Mismatch,
}

/// A decoded literal's reference, kind and vertices.
type Shape = (i64, String, Vec<(i64, i64)>);

/// One side of the relation: its column and the shape each of its literals decodes to.
struct Side {
    column: String,
    shapes: Vec<(String, Shape)>,
}

/// JSON pointers of detected constructors, in argument order.
pub(super) fn sites(node: &Value, path: &str) -> Vec<String> {
    if source_column(node).is_some_and(|(_, call)| call == AUTO) {
        return vec![path.to_owned()];
    }
    match node {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .flat_map(|(i, item)| sites(item, &format!("{path}/{i}")))
            .collect(),
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(key, value)| sites(value, &format!("{path}/{key}")))
            .collect(),
        _ => Vec::new(),
    }
}

fn side(tree: &Value, path: &str, input: &DatabricksInput) -> Result<(Kind, Side), Refusal> {
    let shape = tree.pointer(path).ok_or_else(literal_only)?;
    let (col, call) = source_column(shape).ok_or_else(literal_only)?;
    let d = decoder(shape, &qualified(col)?, call)?.ok_or_else(literal_only)?;
    let (key, bound) = bound_column(col, input).map_err(|_| literal_only())?;
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| k == &key)
        .filter(|_| bound == DuckdbType::Varchar)
        .ok_or_else(literal_only)?;
    let mut distinct: Vec<&String> = values.iter().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let shapes = distinct
        .into_iter()
        .map(|v| Ok((v.clone(), decoded(d, v)?.ok_or_else(literal_only)?)))
        .collect::<Result<Vec<_>, Refusal>>()?;
    Ok((
        Kind {
            geographic: d.geographic,
            auto: d.auto,
            tolerant: d.tolerant,
        },
        Side {
            column: format!("`{key}`"),
            shapes,
        },
    ))
}

/// Bounds of a point or of an axis-aligned rectangle given in cyclic order.
fn bounds(kind: &str, p: &[(i64, i64)]) -> Option<[i64; 4]> {
    let box_of =
        |a: (i64, i64), c: (i64, i64)| [a.0.min(c.0), a.1.min(c.1), a.0.max(c.0), a.1.max(c.1)];
    match (kind, p) {
        (POINT, [a]) => Some(box_of(*a, *a)),
        (POLYGON, [a, _, c, _, last]) => {
            let mut corners = p[..4].to_vec();
            corners.sort_unstable();
            corners.dedup();
            let axis = |f: fn(&(i64, i64)) -> i64| {
                let mut v: Vec<i64> = p.iter().map(f).collect();
                v.sort_unstable();
                v.dedup();
                v.len()
            };
            let aligned = p.windows(2).all(|e| e[0].0 == e[1].0 || e[0].1 == e[1].1);
            (a == last
                && corners.len() == CORNERS
                && axis(|v| v.0) == SIDES
                && axis(|v| v.1) == SIDES
                && aligned)
                .then(|| box_of(*a, *c))
        }
        _ => None,
    }
}

fn planar(name: &str, a: [i64; 4], b: [i64; 4]) -> bool {
    let covers = a[0] <= b[0] && a[1] <= b[1] && b[2] <= a[2] && b[3] <= a[3];
    let apart = a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3];
    match name {
        CONTAINS if a[0] != a[2] && b[0] == b[2] => {
            b[0] > a[0] && b[0] < a[2] && b[1] > a[1] && b[1] < a[3]
        }
        "ST_COVERS" => covers,
        CONTAINS => covers,
        "ST_INTERSECTS" => !apart,
        _ => apart,
    }
}

/// Mirrors the reader's arc test; a near-tie off the equator is outside the proved domain.
fn spherical(name: &str, ring: &[(i64, i64)], point: (i64, i64)) -> Result<bool, Refusal> {
    let strict = name == CONTAINS;
    let (west, east) = (ring[0].0.min(ring[2].0), ring[0].0.max(ring[2].0));
    let (south, north) = (ring[0].1.min(ring[2].1), ring[0].1.max(ring[2].1));
    let exact = |v: i64| i32::try_from(v).map(f64::from).map_err(|_| literal_only());
    let deg = |v: i64| exact(v).map(f64::to_radians);
    let inside = if point.0 < west || point.0 > east {
        false
    } else if point.0 == west || point.0 == east {
        !strict && (south..=north).contains(&point.1)
    } else {
        let middle = (exact(point.0)? - exact(east + west)? / 2.0).to_radians();
        let y = deg(point.1)?.tan() * (deg(east - west)? / 2.0).cos() / middle.cos();
        let (s, n) = (deg(south)?.tan(), deg(north)?.tan());
        if point.1 != 0 && (y - s).abs().min((y - n).abs()) < TIE {
            return Err(literal_only());
        }
        if strict {
            s < y && y < n
        } else {
            s <= y && y <= n
        }
    };
    Ok(if name == DISJOINT { !inside } else { inside })
}

fn answer(name: &str, on_sphere: bool, a: &Shape, b: &Shape) -> Result<Answer, Refusal> {
    let ((sa, ka, pa), (sb, kb, pb)) = (a, b);
    if on_sphere {
        if ka != POLYGON || kb != POINT || !validity(ka, pa)? {
            return Err(literal_only());
        }
        return spherical(name, pa, pb[0]).map(Answer::Holds);
    }
    if sa != sb {
        return Ok(Answer::Mismatch);
    }
    match (bounds(ka, pa), bounds(kb, pb)) {
        (Some(x), Some(y)) => Ok(Answer::Holds(planar(name, x, y))),
        _ => Err(literal_only()),
    }
}

/// Reads ST_CONTAINS, ST_COVERS, ST_INTERSECTS and ST_DISJOINT, or their null test, per literal pair.
pub(super) fn relation(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let mut tree = normalized(node);
    let found = sites(&tree, "");
    let [left_path, right_path] = found.as_slice() else {
        return Ok(None);
    };
    let (dl, left) = side(&tree, left_path, input)?;
    let (dr, right) = side(&tree, right_path, input)?;
    if dl.tolerant || dr.tolerant || !dl.auto || !dr.auto || dl.geographic != dr.geographic {
        return Ok(None);
    }
    let on_sphere = dl.geographic;
    for (path, operand) in [left_path, right_path].into_iter().zip(OPERANDS) {
        *tree.pointer_mut(path).ok_or_else(literal_only)? = formula(operand)?;
    }
    for name in NAMES {
        let read = reader_relation(name, OPERANDS[0], OPERANDS[1], on_sphere);
        let null_test = if matches_formula(&tree, &read)? {
            false
        } else if matches_formula(&tree, &format!("({read} IS NULL)"))? {
            true
        } else {
            continue;
        };
        let mut pairs = String::new();
        for (l, a) in &left.shapes {
            let mut row = String::new();
            for (r, b) in &right.shapes {
                let value = match answer(name, on_sphere, a, b)? {
                    Answer::Holds(holds) => {
                        if !null_test && holds { "TRUE" } else { "FALSE" }.to_owned()
                    }
                    Answer::Mismatch => format!(
                        "CAST(RAISE_ERROR({}) AS BOOLEAN)",
                        string_literal(&tagged(node, MISMATCH).ok_or_else(literal_only)?)
                    ),
                };
                row.push_str(&format!(" WHEN {} THEN {value}", string_literal(r)));
            }
            pairs.push_str(&format!(
                " WHEN {} THEN CASE {}{row} END",
                string_literal(l),
                right.column
            ));
        }
        let present = if left.shapes.is_empty() || right.shapes.is_empty() {
            "CAST(NULL AS BOOLEAN)".to_owned()
        } else {
            format!("CASE {}{pairs} END", left.column)
        };
        let sql = format!(
            "CASE WHEN {} IS NULL OR {} IS NULL THEN {} ELSE {present} END",
            left.column,
            right.column,
            if null_test { "TRUE" } else { "NULL" }
        );
        return Ok(Some((sql, DuckdbType::Boolean)));
    }
    Ok(None)
}
