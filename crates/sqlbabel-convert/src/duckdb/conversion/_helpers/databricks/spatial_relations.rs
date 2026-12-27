//! Relations between two detected literal shapes, read back per pair of literals.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial_relations::main::relation::relation as reader_relation;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::spatial::normalized;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::{
    AUTO, POINT, POLYGON, decoded, decoder, literal_only, source_column, tagged, validity,
};
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};
use sqlbabel_blocks::steps::main::same::same;

const NAMES: [&str; 4] = ["ST_CONTAINS", "ST_COVERS", "ST_INTERSECTS", "ST_DISJOINT"];
const OPERANDS: [&str; 2] = ["lhs", "rhs"];
const MISMATCH: &str = ": Incompatible SRID";
const TIE: f64 = 1e-12;
const CONTAINS: &str = "ST_CONTAINS";
const DISJOINT: &str = "ST_DISJOINT";
const CORNERS: usize = 4;
const SIDES: usize = 2;
const AZIMUTH: &str = "ST_AZIMUTH";
const DISTANCE: &str = "ST_DISTANCE";
const TWO_POINTS: &str = ": Expected two points";
/// The measure a wrapping expression reads, bound as a Databricks lambda parameter.
const MEASURE: &str = "relation_value";
/// The reader raises within 1e-6 of the radius; a wider band covers libm differences.
const RADIUS_BAND: f64 = 1e-3;
/// Twice the reader's earth radius in metres.
const DIAMETER: f64 = 12_742_020.0;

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

/// Reads ST_CONTAINS, ST_COVERS, ST_INTERSECTS, ST_DISJOINT, their null test, then the measures, per literal pair.
pub(super) fn relation(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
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
    measured((&tree, node), (input, log), on_sphere, (&left, &right))
}

/// A JSON pointer to the first node of `tree` equal to `expected`.
fn find(tree: &Value, expected: &Value, path: &str) -> Option<String> {
    if same(tree, expected) {
        return Some(path.to_owned());
    }
    match tree {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| find(item, expected, &format!("{path}/{i}"))),
        Value::Object(fields) => fields
            .iter()
            .find_map(|(key, value)| find(value, expected, &format!("{path}/{key}"))),
        _ => None,
    }
}

/// Every integer literal in `tree`, the candidates for a distance threshold.
fn integers(tree: &Value) -> Vec<i64> {
    let mut found: Vec<i64> = Vec::new();
    match tree {
        Value::Array(items) => {
            for item in items {
                found.extend(integers(item));
            }
        }
        Value::Object(fields) => {
            if let Some(text) = fields.get("literal").and_then(|l| l["value"].as_str())
                && let Ok(value) = text.parse::<i64>()
            {
                found.push(value);
            }
            for value in fields.values() {
                found.extend(integers(value));
            }
        }
        _ => {}
    }
    found
}

/// The reader's ST_DWITHIN over its great-circle distance.
fn within_read(distance: &str, radius: i64) -> String {
    let guard = raised("Distance too close to the requested threshold");
    format!(
        "list_transform([{distance}],lambda d: CASE WHEN d = 0 THEN TRUE WHEN abs(d - {radius}) < 1e-6 THEN {guard} ELSE d < {radius} END)[1]"
    )
}

/// A pair's measure as Databricks computes the reader's formula over the literal coordinates.
fn measure(
    name: &str,
    on_sphere: bool,
    (a, b): (&Shape, &Shape),
    node: &Value,
) -> Result<String, Refusal> {
    let raise = |suffix: &str| -> Result<String, Refusal> {
        let message = tagged(node, suffix).ok_or_else(literal_only)?;
        Ok(format!(
            "CAST(RAISE_ERROR({}) AS DOUBLE)",
            string_literal(&message)
        ))
    };
    let ((sa, ka, pa), (sb, kb, pb)) = (a, b);
    if on_sphere {
        if name == AZIMUTH && (pa.len() != 1 || pb.len() != 1) {
            return raise(TWO_POINTS);
        }
        let ([(ax, ay)], [(bx, by)]) = (pa.as_slice(), pb.as_slice()) else {
            return Err(literal_only());
        };
        let dx = bx - ax;
        if name == DISTANCE {
            let dy = by - ay;
            return Ok(format!(
                "12742020 * ASIN(SQRT(LEAST(1.0, POW(SIN(RADIANS({dy}) / 2), 2) + COS(RADIANS({ay})) * COS(RADIANS({by})) * POW(SIN(RADIANS({dx}) / 2), 2))))"
            ));
        }
        if (ax, ay) == (bx, by) {
            return Err(literal_only());
        }
        let turn = if bx < ax { "2 * PI()" } else { "0" };
        return Ok(format!(
            "ATAN2(SIN(RADIANS({dx})) * COS(RADIANS({by})), COS(RADIANS({ay})) * SIN(RADIANS({by})) - SIN(RADIANS({ay})) * COS(RADIANS({by})) * COS(RADIANS({dx}))) + {turn}"
        ));
    }
    if sa != sb {
        return raise(MISMATCH);
    }
    let (Some(x), Some(y)) = (bounds(ka, pa), bounds(kb, pb)) else {
        return Err(literal_only());
    };
    if name == DISTANCE {
        let dx = 0.max(x[0] - y[2]).max(y[0] - x[2]);
        let dy = 0.max(x[1] - y[3]).max(y[1] - x[3]);
        return Ok(format!("SQRT(POW({dx}, 2) + POW({dy}, 2))"));
    }
    if x[0] != x[2] || y[0] != y[2] || x == y {
        return Err(literal_only());
    }
    let turn = if y[0] < x[0] { "2 * PI()" } else { "0" };
    Ok(format!("ATAN2({}, {}) + {turn}", y[0] - x[0], y[1] - x[1]))
}

/// Whether two points lie within `radius` metres; a distance near the radius is not provable here.
fn within((a, b): (&Shape, &Shape), radius: i64) -> Result<String, Refusal> {
    let ([(ax, ay)], [(bx, by)]) = (a.2.as_slice(), b.2.as_slice()) else {
        return Err(literal_only());
    };
    let rad = |v: i64| {
        i32::try_from(v)
            .map(|v| f64::from(v).to_radians())
            .map_err(|_| literal_only())
    };
    let h = (rad(by - ay)? / 2.0).sin().powi(2)
        + rad(*ay)?.cos() * rad(*by)?.cos() * (rad(bx - ax)? / 2.0).sin().powi(2);
    let d = DIAMETER * h.min(1.0).sqrt().asin();
    let r = i32::try_from(radius)
        .map(f64::from)
        .map_err(|_| literal_only())?;
    if (ax, ay) == (bx, by) {
        return Ok("TRUE".to_owned());
    }
    if (d - r).abs() < RADIUS_BAND {
        return Err(literal_only());
    }
    Ok(if d < r { "TRUE" } else { "FALSE" }.to_owned())
}

/// Reads ST_AZIMUTH, ST_DISTANCE or ST_DWITHIN per literal pair, inside whatever reads the result.
fn measured(
    (tree, node): (&Value, &Value),
    (input, log): (&DatabricksInput, &ProvenanceLog),
    on_sphere: bool,
    (left, right): (&Side, &Side),
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let [lhs, rhs] = OPERANDS;
    let distance = reader_relation(DISTANCE, lhs, rhs, on_sphere);
    let radii: Vec<i64> = integers(tree);
    let mut reads: Vec<(Value, Option<i64>, &str)> = Vec::new();
    if on_sphere {
        for radius in radii {
            reads.push((
                formula(&within_read(&distance, radius))?,
                Some(radius),
                DISTANCE,
            ));
        }
    }
    for name in [AZIMUTH, DISTANCE] {
        reads.push((
            formula(&reader_relation(name, lhs, rhs, on_sphere))?,
            None,
            name,
        ));
    }
    let Some((path, radius, name)) = reads
        .iter()
        .find_map(|(read, radius, name)| Some((find(tree, read, "")?, *radius, *name)))
    else {
        return Ok(None);
    };
    let (ty, sql_type) = match radius {
        Some(_) => (DuckdbType::Boolean, "BOOLEAN"),
        None => (DuckdbType::Double, "DOUBLE"),
    };
    let mut pairs = String::new();
    for (l, a) in &left.shapes {
        let mut row = String::new();
        for (r, b) in &right.shapes {
            let value = match radius {
                Some(radius) => within((a, b), radius)?,
                None => measure(name, on_sphere, (a, b), node)?,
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
        format!("CAST(NULL AS {sql_type})")
    } else {
        format!("CASE {}{pairs} END", left.column)
    };
    let value = format!(
        "CASE WHEN {} IS NULL OR {} IS NULL THEN CAST(NULL AS {sql_type}) ELSE {present} END",
        left.column, right.column
    );
    if path.is_empty() {
        return Ok(Some((value, ty)));
    }
    let mut outer = tree.clone();
    *outer.pointer_mut(&path).ok_or_else(literal_only)? = formula(MEASURE)?;
    let mut local = input.clone();
    local.columns.push((MEASURE.to_owned(), ty));
    let (sql, read) = expression(&outer, &local, log)?;
    Ok(Some((
        format!("TRANSFORM(ARRAY({value}), {MEASURE} -> {sql})[0]"),
        read,
    )))
}
