//! Length and perimeter of closed literal shapes. Spherical results require whole kilometres.

use serde_json::Value;
use sqlbabel_blocks::spatial::main::{
    planar_measure::planar_measure, spherical_measure::spherical_measure,
};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::spatial::{invalid, vertices};
use crate::duckdb::conversion::constants::{DOUBLE_ZERO, MAX_FRACTION_DIGITS};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const EARTH_DIAMETER_KM: f64 = 12742.02;
const ROUND_MARGIN: f64 = 1e-6;

fn length(text: &str, line: bool, geo: bool) -> Result<f64, Refusal> {
    let mut rest = if !geo && let Some(body) = text.strip_prefix("GEOMETRYCOLLECTION(") {
        body.strip_suffix(')').ok_or_else(invalid)?
    } else {
        text
    };
    let mut total = DOUBLE_ZERO;
    loop {
        let end = rest.find(if rest.starts_with("POLYGON(") {
            ")),"
        } else {
            "),"
        });
        let (member, next) = match end {
            Some(i) if rest != text => {
                rest.split_at(i + if rest.starts_with("POLYGON(") { 2 } else { 1 })
            }
            _ => (rest, ""),
        };
        let points = vertices(member, geo)?;
        if member.starts_with(if line { "LINESTRING(" } else { "POLYGON(" }) {
            for edge in points.windows(2) {
                let (a, b) = (edge[0], edge[1]);
                let x = f64::from(a.0.abs_diff(b.0));
                let y = f64::from(a.1.abs_diff(b.1));
                total += if geo {
                    let half = |d: f64| (d.to_radians() / 2.0).sin().powi(2);
                    let cosine = |n: i32| f64::from(n).to_radians().cos();
                    EARTH_DIAMETER_KM
                        * (half(y) + cosine(a.1) * cosine(b.1) * half(x))
                            .min(1.0)
                            .sqrt()
                            .asin()
                } else {
                    (x * x + y * y).sqrt()
                };
            }
        }
        if next.is_empty() {
            return Ok(total);
        }
        rest = &next[1..];
    }
}

fn kilometres(node: &Value, expr: &str) -> Result<Option<String>, Refusal> {
    let divisor = "CAST(CAST(1000 AS DECIMAL(4,0)) AS DOUBLE)";
    let km = format!(
        r#"(CAST(round((CASE WHEN {divisor} = 0 THEN CAST(CAST('sqlbabel:100051#?: Division by zero' AS INTEGER) AS "NULL") ELSE CAST({expr} AS DOUBLE) / {divisor} END), 0) AS DOUBLE) + 0.0)"#
    );
    if matches_formula(node, &km)? {
        return Ok(Some(String::new()));
    }
    let between = &node["paren"]["this"]["between"];
    let bound = |k: &str| {
        let text = between[k]["cast"]["this"]["cast"]["this"]["literal"]["value"].as_str()?;
        let Ok(n) = text.parse::<u32>() else {
            return None;
        };
        Some(n)
    };
    let (Some(lo), Some(hi)) = (bound("low"), bound("high")) else {
        return Ok(None);
    };
    let cast = |n: u32| {
        format!(
            "CAST(CAST({n} AS DECIMAL({},0)) AS DOUBLE)",
            n.to_string().len()
        )
    };
    let expected = format!(
        "(CAST({km} AS DOUBLE) BETWEEN {} AND {})",
        cast(lo),
        cast(hi)
    );
    Ok(matches_formula(node, &expected)?.then(|| format!(" BETWEEN {lo} AND {hi}")))
}

pub(super) fn haversine(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some((_, table)) = &input.relation else {
        return Ok(None);
    };
    if !matches!(input.numeric_values.len(), 2 | 4) || node.get("paren").is_none() {
        return Ok(None);
    }
    let mut args: Vec<String> = Vec::new();
    let mut cols: Vec<String> = Vec::new();
    for (key, values) in &input.numeric_values {
        if !input.columns.contains(&(key.clone(), DuckdbType::Double))
            || !values
                .iter()
                .flatten()
                .all(|v| v.abs() <= f64::from(super::spatial::HALF_TURN))
        {
            return Ok(None);
        }
        args.push(format!("radians(CAST(\"{table}\".\"{key}\" AS DOUBLE))"));
        cols.push(format!("`{key}`"));
    }
    args.resize(
        4,
        "radians(CAST(CAST(0 AS DECIMAL(1,0)) AS DOUBLE))".to_owned(),
    );
    let body = format!(
        "list_transform([row({})], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL OR p[3] IS NULL OR p[4] IS NULL THEN NULL ELSE 2 * 6371 * asin(sqrt(least(1.0, greatest(0.0, pow(sin((p[3] - p[1]) / 2), 2) + cos(p[1]) * cos(p[3]) * pow(sin((p[4] - p[2]) / 2), 2))))) END)[1]",
        args.join(", ")
    );
    let missing = cols
        .iter()
        .map(|v| format!("{v} IS NULL"))
        .collect::<Vec<_>>()
        .join(" OR ");
    if matches_formula(node, &format!("({body} IS NULL)"))? {
        return Ok(Some((format!("({missing})"), DuckdbType::Boolean)));
    }
    cols.resize(4, "0".to_owned());
    let [a, b, c, d] = cols.as_slice() else {
        return Err(invalid());
    };
    for digits in 1..=MAX_FRACTION_DIGITS {
        let scale = format!("CAST(1e{digits} AS DOUBLE)");
        if matches_formula(
            node,
            &format!("(round(CAST({body} AS DOUBLE) * {scale}) / {scale} + 0.0)"),
        )? {
            let angle = format!(
                "POW(SIN((RADIANS({c}) - RADIANS({a})) / 2), 2) + COS(RADIANS({a})) * COS(RADIANS({c})) * POW(SIN((RADIANS({d}) - RADIANS({b})) / 2), 2)"
            );
            return Ok(Some((
                format!(
                    "CASE WHEN {missing} THEN NULL ELSE ROUND(12742 * ASIN(SQRT(LEAST(1D, GREATEST(0D, {angle})))) * 1E{digits}) / 1E{digits} END"
                ),
                DuckdbType::Double,
            )));
        }
    }
    Ok(None)
}

pub(super) fn measurement(
    node: &Value,
    key: &str,
    values: &[String],
    geo: bool,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    for name in ["ST_LENGTH", "ST_PERIMETER"] {
        let expr = if geo {
            spherical_measure(name, "NULL")
        } else {
            planar_measure(name, "NULL")
        };
        if values.is_empty() && matches_formula(node, &format!("({expr} IS NULL)"))? {
            return Ok(Some((format!("(`{key}` IS NULL)"), DuckdbType::Boolean)));
        }
        let mut suffix = String::new();
        let mut factor = None;
        if geo {
            let Some(condition) = kilometres(node, &expr)? else {
                continue;
            };
            suffix = condition;
            factor = Some(1.0);
        } else if !matches_formula(node, &expr)? {
            for digits in 1..=MAX_FRACTION_DIGITS {
                let scale = format!("CAST(1e{digits} AS DOUBLE)");
                if matches_formula(
                    node,
                    &format!("(round(CAST({expr} AS DOUBLE) * {scale}) / {scale} + 0.0)"),
                )? {
                    factor = Some(10_f64.powi(i32::try_from(digits).map_err(|_| invalid())?));
                    break;
                }
            }
            if factor.is_none() {
                continue;
            }
        }
        let mut sql = format!("CASE `{key}`");
        for v in values {
            let mut n = length(v, matches!(name, "ST_LENGTH"), geo)?;
            if let Some(f) = factor {
                let scaled = n * f;
                if (scaled.fract() - 0.5).abs() < ROUND_MARGIN + scaled * f64::EPSILON * 32.0 {
                    return Err(invalid());
                }
                n = scaled.round() / f;
            } else if n.fract() != DOUBLE_ZERO {
                return Err(invalid());
            }
            sql.push_str(&format!(
                " WHEN {} THEN CAST('{n}' AS DOUBLE)",
                string_literal(v)
            ));
        }
        let ty = if suffix.is_empty() {
            DuckdbType::Double
        } else {
            DuckdbType::Boolean
        };
        return Ok(Some((
            format!("({sql} WHEN NULL THEN CAST(NULL AS DOUBLE) END{suffix})"),
            ty,
        )));
    }
    Ok(None)
}
