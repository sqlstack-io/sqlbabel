//! Point literals whose coordinates survive BigQuery's rendering as well-known text.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::{float_string, float_text_sql};
use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    expression, including_geography,
};
use crate::bigquery::conversion::_helpers::expressions::literals::text_value;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{outside_function, quoted};
use crate::bigquery::conversion::constants::{DOUBLE_ZERO, LATITUDE_LIMIT, LONGITUDE_LIMIT};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Stay within the unwrapped longitude range and six decimal places of a degree.
fn coordinate(value: &Emitted, limit: i32) -> Option<String> {
    match value.constant {
        Some(Constant::Int(n)) if n.unsigned_abs() <= u64::from(limit.unsigned_abs()) => {
            Some(n.to_string())
        }
        Some(Constant::Float(n)) => decimal(n, limit),
        _ => None,
    }
}

/// BigQuery drops the sign of zero in WKT and writes small coordinates in scientific notation.
fn decimal(n: f64, limit: i32) -> Option<String> {
    (n.abs() <= f64::from(limit) && format!("{n:.6}").parse::<f64>() == Ok(n))
        .then(|| float_string(if n == DOUBLE_ZERO { DOUBLE_ZERO } else { n }))
}

/// A direct column of the literal relation has a closed set of possible inputs.
fn proven(value: &Emitted, site: Site<'_>, accepts: impl Fn(&Emitted) -> bool) -> bool {
    if value.constant.is_some() {
        return accepts(value);
    }
    let scope = site.scope;
    if site.outputs || !scope.variables.is_empty() {
        return false;
    }
    let Some(rows) = &scope.input_rows else {
        return false;
    };
    let Some(index) = scope
        .columns
        .iter()
        .position(|(name, _)| quoted(name) == value.sql)
    else {
        return false;
    };
    rows.iter().all(|row| accepts(&row[index]))
}

/// Canonical short edges cannot cross the antimeridian or collapse to one vertex.
fn canonical(text: &str) -> bool {
    let vertex = |pair: &str| {
        let (x, y) = pair.split_once(' ')?;
        let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>()) else {
            return None;
        };
        (format!(
            "{} {}",
            decimal(x, LONGITUDE_LIMIT)?,
            decimal(y, LATITUDE_LIMIT)?
        ) == pair)
            .then_some((x, y))
    };
    let Some(body) = text.strip_suffix(')') else {
        return false;
    };
    if let Some(pair) = body.strip_prefix("POINT(") {
        return vertex(pair).is_some();
    }
    if let Some((a, b)) = body
        .strip_prefix("LINESTRING(")
        .and_then(|line| line.split_once(", "))
        && let (Some((x, y)), Some((u, v))) = (vertex(a), vertex(b))
    {
        return a != b
            && (x - u).abs() < f64::from(LONGITUDE_LIMIT)
            && y.abs() < f64::from(LATITUDE_LIMIT)
            && v.abs() < f64::from(LATITUDE_LIMIT);
    }
    false
}

/// Keep GEOGRAPHY distinct from STRING until ST_ASTEXT or an allowed final projection.
pub(crate) fn geography(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    match (name, args) {
        ("ST_ASTEXT", [point]) => {
            let point = including_geography(point, site)?;
            if point.data_type == BigqueryType::Geography {
                return Ok(Emitted {
                    data_type: BigqueryType::String,
                    ..point
                });
            }
        }
        ("ST_GEOGFROM" | "ST_GEOGFROMTEXT", [arg]) => {
            let text = expression(arg, site)?;
            if text.data_type == BigqueryType::String
                && proven(&text, site, |cell| match &cell.constant {
                    Some(Constant::Null) => true,
                    Some(Constant::Text(s)) => {
                        s.is_empty()
                            || s.starts_with(|c: char| !c.is_ascii() && c.is_alphabetic())
                            || canonical(s)
                    }
                    _ => false,
                })
            {
                let s = text.sql;
                return Ok(typed(
                    format!(
                        "CASE WHEN {s} = '' OR unicode({s}) > 127 THEN error('argument rejected: invalid geography text') ELSE {s} END"
                    ),
                    BigqueryType::Geography,
                ));
            }
            return Err(outside_function(name,"only canonical WKT points and two-vertex lines with verified coordinates are supported".to_owned()));
        }
        ("ST_GEOGPOINT", [longitude, latitude]) => {
            let x = expression(longitude, site)?;
            let y = expression(latitude, site)?;
            if let (Some(x), Some(y)) = (
                coordinate(&x, LONGITUDE_LIMIT),
                coordinate(&y, LATITUDE_LIMIT),
            ) {
                return Ok(Emitted {
                    data_type: BigqueryType::Geography,
                    ..text_value(&format!("POINT({x} {y})"))
                });
            }
            if (x.constant == Some(Constant::Null) && coordinate(&y, LATITUDE_LIMIT).is_some())
                || (y.constant == Some(Constant::Null) && coordinate(&x, LONGITUDE_LIMIT).is_some())
            {
                return Ok(null_of(BigqueryType::Geography));
            }
            let valid = |v: &Emitted, limit| {
                matches!(v.constant, Some(Constant::Null))
                    || matches!(v.constant, Some(Constant::Float(n)) if !n.is_finite())
                    || coordinate(v, limit).is_some()
            };
            if matches!(x.data_type, BigqueryType::Float64 | BigqueryType::Int64)
                && matches!(y.data_type, BigqueryType::Float64 | BigqueryType::Int64)
                && proven(&x, site, |v| valid(v, LONGITUDE_LIMIT))
                && proven(&y, site, |v| valid(v, LATITUDE_LIMIT))
            {
                let (x, y) = (x.sql, y.sql);
                let render =
                    |v: &str| float_text_sql(&format!("(CAST({v} AS DOUBLE) + 0.0)"), false);
                return Ok(typed(
                    format!(
                        "CASE WHEN {x} IS NULL OR {y} IS NULL THEN NULL WHEN NOT isfinite({x}) OR NOT isfinite({y}) THEN error('argument rejected: nonfinite coordinate') ELSE 'POINT(' || {} || ' ' || {} || ')' END",
                        render(&x),
                        render(&y)
                    ),
                    BigqueryType::Geography,
                ));
            }
        }
        _ => {}
    }
    Err(outside_function(name, "only literal points within longitude and latitude bounds with at most six decimal places are supported".to_owned()))
}
