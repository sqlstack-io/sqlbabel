//! Scalar projections of checked, canonical WKT values in closed inputs.

use serde_json::Value;
use sqlbabel_blocks::spatial::main::{
    decode_shape::decode_shape, planar_measure::planar_measure,
    spherical_measure::spherical_measure,
};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::json_kinds::guard_tag;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    formula, matches_formula, qualified,
};
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{
    CAST_RULE, DOUBLE_ZERO, MAX_DECIMAL_PRECISION, MAX_FRACTION_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const ANGLE_TOLERANCE: f64 = 1e-9;
const HALF_TURN: u32 = 180;
const MAX_COORDINATE: u32 = 80;

fn invalid() -> Refusal {
    outside(
        "geometry",
        "expected a checked shape over canonical integer coordinates".to_owned(),
    )
}

fn vertices(text: &str, spherical: bool) -> Result<Vec<(i32, i32)>, Refusal> {
    let (kind, body) = text.split_once('(').ok_or_else(invalid)?;
    let body = body.strip_suffix(')').ok_or_else(invalid)?;
    let body = if matches!(kind, "POLYGON") {
        body.strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .ok_or_else(invalid)?
    } else {
        body
    };
    let mut points: Vec<(i32, i32)> = Vec::new();
    for pair in body.split(',') {
        let (x, y) = pair.split_once(' ').ok_or_else(invalid)?;
        let x = x.parse::<i32>().map_err(|_| invalid())?;
        let y = y.parse::<i32>().map_err(|_| invalid())?;
        if format!("{x} {y}") != pair
            || (spherical
                && (y.unsigned_abs() > MAX_COORDINATE
                    || x.unsigned_abs()
                        >= if matches!(kind, "LINESTRING") {
                            HALF_TURN
                        } else {
                            MAX_COORDINATE + 1
                        }))
        {
            return Err(invalid());
        }
        points.push((x, y));
    }
    match (kind, points.as_slice()) {
        ("POINT", [_]) => {}
        ("LINESTRING", [a, b]) if a != b && (!spherical || a.0.abs_diff(b.0) != HALF_TURN) => {}
        ("LINESTRING", [a, b, c])
            if a != b
                && b != c
                && a != c
                && (!spherical || points.iter().all(|p| p.0.unsigned_abs() <= MAX_COORDINATE)) => {}
        ("POLYGON", [a, b, c, d]) if !spherical && a == d && turn(*a, *b, *c) != 0 => {}
        ("POLYGON", [a, b, c, d, e])
            if a == e
                && a.0 != c.0
                && a.1 != c.1
                && ((a.0 == b.0 && b.1 == c.1 && c.0 == d.0 && d.1 == a.1)
                    || (a.1 == b.1 && b.0 == c.0 && c.1 == d.1 && d.0 == a.0)) => {}
        _ => return Err(invalid()),
    }
    Ok(points)
}

fn turn(a: (i32, i32), b: (i32, i32), c: (i32, i32)) -> i128 {
    let diff = |x: i32, y: i32| i128::from(x) - i128::from(y);
    diff(b.0, a.0) * diff(c.1, a.1) - diff(b.1, a.1) * diff(c.0, a.0)
}

fn shape_column(node: &Value) -> Option<&Value> {
    let raw = &node["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    raw["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0].get("column")
}

fn reference(node: &Value, source: &str, tag: &str) -> Result<(bool, i32), Refusal> {
    let raw = format!(
        r"list_transform([{source}], lambda raw: IF(regexp_matches(raw, '^\s*[\{{\[]'), raw, upper(raw)))[1]"
    );
    for (geo, id) in [(true, 4326), (false, 0), (false, 3857), (false, 4326)] {
        let (name, srid, guard) = if geo {
            ("TO_GEOGRAPHY", id.to_string(), String::new())
        } else if id == 0 {
            ("TO_GEOMETRY", "coalesce(g[2],0)".to_owned(), String::new())
        } else {
            (
                "TO_GEOMETRY",
                id.to_string(),
                format!("coalesce(g[2],{id}) = {id} AND "),
            )
        };
        let expected =
            decode_shape((&raw, &srid, &guard), name, geo, false).replace("#?", &format!("#{tag}"));
        if matches_formula(node, &expected)? {
            return Ok((geo, id));
        }
    }
    Err(invalid())
}

fn extent(name: &str, p: &[(i32, i32)], geo: bool) -> Result<f64, Refusal> {
    let min = name.ends_with("MIN");
    let x = name.starts_with("ST_X");
    let choose = if min { f64::min } else { f64::max };
    if geo && p.len() > 1 {
        let [a, b] = p else { return Err(invalid()) };
        let dx = a.0.abs_diff(b.0);
        if x && dx > HALF_TURN {
            return Ok(if min { -180.0 } else { 180.0 });
        }
        if !x {
            if a.1 != b.1 {
                return Err(invalid());
            }
            let y = f64::from(a.1);
            let angle = f64::from(dx.min(360 - dx)).to_radians() / 2.0;
            return Ok(choose(
                y,
                (y.to_radians().tan() / angle.cos()).atan().to_degrees(),
            ));
        }
    }
    p.iter()
        .map(|v| f64::from(if x { v.0 } else { v.1 }))
        .reduce(choose)
        .ok_or_else(invalid)
}

fn extent_output(
    node: &Value,
    expr: &str,
    sql: String,
    values: &[f64],
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if matches_formula(node, expr)? {
        return Ok(Some((sql, DuckdbType::Double)));
    }
    let right =
        &node["paren"]["this"]["gt"]["right"]["cast"]["this"]["cast"]["this"]["literal"]["value"];
    if let Some(text) = right.as_str()
        && let Ok(n) = text.parse::<u32>()
    {
        let digits = n.to_string().len();
        let expected =
            format!("(CAST({expr} AS DOUBLE) > CAST(CAST({n} AS DECIMAL({digits},0)) AS DOUBLE))");
        if matches_formula(node, &expected)?
            && values
                .iter()
                .all(|v| (v - f64::from(n)).abs() > ANGLE_TOLERANCE)
        {
            return Ok(Some((
                format!("({sql} > CAST({n} AS DOUBLE))"),
                DuckdbType::Boolean,
            )));
        }
    }
    if node["paren"]["this"].get("add").is_some() && values.iter().all(|n| n.fract() == DOUBLE_ZERO)
    {
        for digits in 1..=MAX_FRACTION_DIGITS {
            let scale = format!("CAST(1e{digits} AS DOUBLE)");
            if matches_formula(
                node,
                &format!("(round(CAST({expr} AS DOUBLE) * {scale}) / {scale} + 0.0)"),
            )? {
                return Ok(Some((sql, DuckdbType::Double)));
            }
        }
    }
    Ok(None)
}

fn projection(
    node: &Value,
    key: &str,
    values: &[String],
    (geo, id): (bool, i32),
) -> Result<(String, DuckdbType), Refusal> {
    let column = format!("`{key}`");
    let null = format!("({column} IS NULL)");
    let rows = values
        .iter()
        .map(|v| vertices(v, geo))
        .collect::<Result<Vec<_>, _>>()?;
    for (expr, sql) in [
        ("(NULL)['wkt']", column.clone()),
        (
            "list_transform([NULL], lambda g: 'SRID=' || g['srid'] || ';' || g['wkt'])[1]",
            format!("CONCAT('SRID={id};', {column})"),
        ),
    ] {
        if matches_formula(node, expr)? {
            return Ok((sql, DuckdbType::Varchar));
        }
        if let Some(prefix) = node["function"]["args"][1]["literal"]["value"].as_str()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b';' | b'('))
            && matches_formula(node, &format!("starts_with({expr}, '{prefix}')"))?
        {
            return Ok((
                format!("STARTSWITH({sql}, '{prefix}')"),
                DuckdbType::Boolean,
            ));
        }
        if matches_formula(node, &format!("({expr} IS NULL)"))? {
            return Ok((null, DuckdbType::Boolean));
        }
    }
    let srid = "CAST((NULL)['srid'] AS DECIMAL(38,0))";
    if matches_formula(node, srid)? {
        return Ok((
            format!("CASE WHEN {column} IS NOT NULL THEN CAST({id} AS DECIMAL(38,0)) END"),
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: 0,
            },
        ));
    }
    if matches_formula(node, &format!("({srid} IS NULL)"))? {
        return Ok((null, DuckdbType::Boolean));
    }
    for name in ["ST_XMIN", "ST_XMAX", "ST_YMIN", "ST_YMAX"] {
        let expr = if geo {
            spherical_measure(name, "NULL")
        } else {
            planar_measure(name, "NULL")
        };
        if matches_formula(node, &format!("({expr} IS NULL)"))? {
            for p in &rows {
                extent(name, p, geo)?;
            }
            return Ok((null, DuckdbType::Boolean));
        }
        let Ok(numbers) = rows
            .iter()
            .map(|p| extent(name, p, geo))
            .collect::<Result<Vec<_>, _>>()
        else {
            continue;
        };
        let mut sql = format!("CASE {column}");
        for (v, n) in values.iter().zip(&numbers) {
            sql.push_str(&format!(
                " WHEN {} THEN CAST('{n}' AS DOUBLE)",
                string_literal(v)
            ));
        }
        if let Some(result) = extent_output(
            node,
            &expr,
            format!("{sql} WHEN NULL THEN CAST(NULL AS DOUBLE) END"),
            &numbers,
        )? {
            return Ok(result);
        }
    }
    Err(invalid())
}

pub(super) fn shape_projection(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if input.text_values.is_empty() {
        return Ok(None);
    }
    let Some(tag) = guard_tag(node) else {
        return Ok(None);
    };
    let mut tree = node.clone();
    let mut stack = vec![&mut tree];
    let (shape, col) = loop {
        let Some(candidate) = stack.pop() else {
            return Ok(None);
        };
        if let Some(col) = shape_column(candidate) {
            let col = col.clone();
            break (candidate, col);
        }
        match candidate {
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => stack.extend(fields.values_mut()),
            _ => {}
        }
    };
    let Ok((key, DuckdbType::Varchar)) = bound_column(&col, input) else {
        return Ok(None);
    };
    let Some((_, values)) = input.text_values.iter().find(|(k, _)| k == &key) else {
        return Ok(None);
    };
    let Ok((geo, id)) = reference(shape, &qualified(&col)?, tag) else {
        return Ok(None);
    };
    *shape = formula("NULL")?;
    let _rule = log.rule(CAST_RULE);
    projection(&tree, &key, values, (geo, id)).map(Some)
}
