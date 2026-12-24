//! Scalar measurements of closed rectangles and single-segment buffers.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::main::{
    buffer::buffer, centre_or_box::centre_or_box, coordinates::coordinates,
    decode_shape::decode_shape, overlay::overlay, spherical_measure::spherical_measure,
};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, vertices};
use crate::duckdb::conversion::constants::{
    DOUBLE_ZERO, MAX_DECIMAL_PRECISION, MAX_FRACTION_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const MARGIN: f64 = 1e-7;
const CHORDS: f64 = 16.0;

fn guard() -> String {
    raised("Outside the supported derived shape domain")
}

fn rounded(node: &Value, expr: &str, n: f64) -> Result<Option<f64>, Refusal> {
    for digits in 1..=MAX_FRACTION_DIGITS {
        let scale = format!("CAST(1e{digits} AS DOUBLE)");
        let expected = format!("(round(CAST({expr} AS DOUBLE) * {scale}) / {scale} + 0.0)");
        if matches_formula(node, &expected)? {
            let factor = 10_f64.powi(i32::try_from(digits).map_err(|_| invalid())?);
            let scaled = n * factor;
            if (scaled.fract().abs() - 0.5).abs() < MARGIN {
                return Err(invalid());
            }
            return Ok(Some(scaled.round() / factor + DOUBLE_ZERO));
        }
    }
    Ok(None)
}

pub(super) fn shape(value: &str, null: &str, ty: &str) -> String {
    let points = coordinates("w");
    format!(
        "list_transform([NULL],lambda g: CASE WHEN g IS NULL THEN {null} ELSE list_transform([g['wkt']],lambda w: list_transform([{points}],lambda p: ({value})::{ty})[1])[1] END)[1]"
    )
}

fn buffered(
    node: &Value,
    key: &str,
    p: &[(i32, i32)],
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    for radius in [-1, 1] {
        let value = buffer(radius, &guard());
        let circle = CHORDS * (std::f64::consts::PI / CHORDS).sin();
        let n = match (radius, p) {
            (1, [])
                if matches_formula(
                    node,
                    &format!("({} IS NULL)", shape(&value, "1", "DOUBLE")),
                )? =>
            {
                return Ok(Some((
                    format!("(`{key}` IS NOT NULL)"),
                    DuckdbType::Boolean,
                )));
            }
            (1, [_]) => circle,
            (1, [a, b]) => {
                circle + 2.0 * f64::from(a.0.abs_diff(b.0)).hypot(f64::from(a.1.abs_diff(b.1)))
            }
            (-1, [a, _, c, _, _]) => {
                let x = f64::from(a.0.abs_diff(c.0)) - 2.0;
                let y = f64::from(a.1.abs_diff(c.1)) - 2.0;
                if x <= DOUBLE_ZERO || y <= DOUBLE_ZERO {
                    continue;
                }
                x * y
            }
            _ => continue,
        };
        if let Some(output) = rounded(node, &shape(&value, &guard(), "DOUBLE"), n)? {
            return Ok(Some((
                format!(
                    "CASE WHEN `{key}` IS NULL THEN RAISE_ERROR('Outside the supported derived shape domain') ELSE CAST('{output}' AS DOUBLE) END"
                ),
                DuckdbType::Double,
            )));
        }
    }
    Ok(None)
}

pub(super) fn derived(
    node: &Value,
    key: &str,
    values: &[String],
    (geo, id): (bool, i32),
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let p = match values {
        [] => Vec::new(),
        [v] => vertices(v, geo)?,
        _ => return Ok(None),
    };
    if geo && p.len() > 1 {
        return Ok(None);
    }
    if !geo && let Some(result) = buffered(node, key, &p)? {
        return Ok(Some(result));
    }
    let dim = r#"list_transform([(NULL)['wkt']],lambda w: CASE WHEN w IS NULL THEN NULL WHEN starts_with(w,'POINT(') THEN (CASE WHEN starts_with(w,'POINT') THEN 0 WHEN starts_with(w,'LINESTRING') THEN 1 ELSE 2 END)::TINYINT ELSE CAST(CAST('Expected a point, line or simple ring' AS INTEGER) AS "NULL") END)[1]"#;
    if matches_formula(node, dim)? && p.len() == 1 {
        return Ok(Some((
            format!("CASE WHEN `{key}` IS NOT NULL THEN CAST(0 AS TINYINT) END"),
            DuckdbType::Signed { bits: 8 },
        )));
    }
    for reader in [
        "IS_NULL", "ST_X", "ST_XMIN", "ST_XMAX", "ST_YMIN", "ST_YMAX", "ST_AREA", "ST_SRID",
    ] {
        let Some(value) = centre_or_box(reader, "ST_ENVELOPE", geo, &guard()) else {
            continue;
        };
        let srid = matches!(reader, "ST_SRID");
        let ty = if srid { "DECIMAL(38,0)" } else { "DOUBLE" };
        let expr = shape(&value, "NULL", ty);
        if matches!(reader, "IS_NULL") {
            if matches_formula(node, &format!("({expr} IS NULL)"))? {
                return Ok(Some((format!("(`{key}` IS NULL)"), DuckdbType::Boolean)));
            }
            continue;
        }
        if !matches_formula(node, &expr)? || p.is_empty() {
            continue;
        }
        let min_x = p.iter().map(|v| v.0).min().ok_or_else(invalid)?;
        let max_x = p.iter().map(|v| v.0).max().ok_or_else(invalid)?;
        let min_y = p.iter().map(|v| v.1).min().ok_or_else(invalid)?;
        let max_y = p.iter().map(|v| v.1).max().ok_or_else(invalid)?;
        let n = match reader {
            "ST_X" | "ST_XMIN" => f64::from(min_x),
            "ST_XMAX" => f64::from(max_x),
            "ST_YMIN" => f64::from(min_y),
            "ST_YMAX" => f64::from(max_y),
            "ST_AREA" => f64::from(max_x.abs_diff(min_x)) * f64::from(max_y.abs_diff(min_y)),
            _ => f64::from(id),
        };
        return Ok(Some((
            format!("CASE WHEN `{key}` IS NOT NULL THEN CAST('{n}' AS {ty}) END"),
            if srid {
                DuckdbType::Decimal {
                    precision: MAX_DECIMAL_PRECISION,
                    scale: 0,
                }
            } else {
                DuckdbType::Double
            },
        )));
    }
    Ok(None)
}

fn region(table: &str, key: &str) -> String {
    let raw = format!(
        r#"list_transform(["{table}"."{key}"], lambda raw: IF(regexp_matches(raw, '^\s*[\{{\[]'), raw, upper(raw)))[1]"#
    );
    decode_shape((&raw, "4326", ""), "TO_GEOGRAPHY", true, false)
}

fn rectangle(v: &[String]) -> Result<(i32, i32, i32), Refusal> {
    let [text] = v else { return Err(invalid()) };
    let points = vertices(text, true)?;
    let [a, _, c, _, _] = points.as_slice() else {
        return Err(invalid());
    };
    if a.1.min(c.1) != 0 {
        return Err(invalid());
    }
    Ok((a.0.min(c.0), a.0.max(c.0), a.1.max(c.1)))
}

fn pair(left: &str, right: &str, reader: &str, name: &str) -> Result<String, Refusal> {
    let value = overlay(reader, name, &guard()).ok_or_else(invalid)?;
    Ok(format!(
        "list_transform([row({left},{right})],lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL ELSE {value} END)[1]"
    ))
}

fn ratio(name: &str, width: i32, height: i32, overlap: i32) -> f64 {
    let half = f64::from(width).to_radians() / 2.0;
    let y = f64::from(height).to_radians();
    let k = y.tan() / half.cos();
    let edge = (half.tan() * y.sin()).atan();
    let arc = (half - f64::from(overlap).to_radians() / 2.0).sin();
    let intersection = 1.0 - (arc * k / (1.0 + k * k).sqrt()).asin() / edge;
    match name {
        "ST_UNION" => 2.0 - intersection,
        "ST_DIFFERENCE" => 1.0 - intersection,
        "ST_SYMDIFFERENCE" => 2.0 * (1.0 - intersection),
        _ => intersection,
    }
}

pub(super) fn overlap(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let [(x, xs), (y, ys)] = input.text_values.as_slice() else {
        return Ok(None);
    };
    let Some((_, table)) = &input.relation else {
        return Ok(None);
    };
    if node.get("paren").is_none() || xs.len() > 1 || ys.len() > 1 {
        return Ok(None);
    }
    let left = region(table, x);
    let right = region(table, y);
    let missing = format!("`{x}` IS NULL OR `{y}` IS NULL");
    let a = rectangle(xs);
    let b = rectangle(ys);
    for name in [
        "ST_DIFFERENCE",
        "ST_INTERSECTION",
        "ST_UNION",
        "ST_SYMDIFFERENCE",
    ] {
        let null = pair(&left, &right, "IS_NULL", name)?;
        let check = matches_formula(node, &format!("({null} IS NULL)"))?;
        if check && (xs.is_empty() || ys.is_empty()) {
            for v in xs.iter().chain(ys) {
                vertices(v, true)?;
            }
            return Ok(Some((format!("({missing})"), DuckdbType::Boolean)));
        }
        let (Ok(&(l, r, h)), Ok(&(u, v, t))) = (a.as_ref(), b.as_ref()) else {
            continue;
        };
        if h != t {
            return Ok(None);
        }
        let common = r.min(v) - l.max(u);
        if check {
            let empty = match name {
                "ST_INTERSECTION" => common < 0,
                "ST_DIFFERENCE" => u <= l && v >= r,
                "ST_SYMDIFFERENCE" => u == l && v == r,
                _ => false,
            };
            return Ok(Some((
                format!("({missing} OR {empty})"),
                DuckdbType::Boolean,
            )));
        }
        if common <= 0 || r - l != v - u || l == u {
            continue;
        }
        let area = spherical_measure("ST_AREA", &left);
        let numerator = pair(&left, &right, "ST_AREA", name)?;
        let expr = format!(
            r#"(CASE WHEN CAST({area} AS DOUBLE) = 0 THEN CAST(CAST('sqlbabel:100051#?: Division by zero' AS INTEGER) AS "NULL") ELSE CAST({numerator} AS DOUBLE) / CAST({area} AS DOUBLE) END)"#
        );
        let mut n = rounded(node, &expr, ratio(name, r - l, h, common))?;
        if n.is_none() && matches!(name, "ST_DIFFERENCE") && l < u {
            n = rounded(node, &pair(&left, &right, "ST_XMIN", name)?, f64::from(l))?;
        }
        if let Some(value) = n {
            return Ok(Some((
                format!("CASE WHEN {missing} THEN NULL ELSE CAST('{value}' AS DOUBLE) END"),
                DuckdbType::Double,
            )));
        }
    }
    Ok(None)
}
