//! A canonical integer point is its own text round trip and has a zero-area extent.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::CAST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside("geometry", "geometry conversion requires canonical two-dimensional integer points with matching coordinate systems".to_owned())
}

fn coordinates(s: &str) -> Result<(i32, i32), Refusal> {
    let (x, y) = s
        .strip_prefix("POINT (")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once(' '))
        .ok_or_else(invalid)?;
    let x = x.parse::<i32>().map_err(|_| invalid())?;
    let y = y.parse::<i32>().map_err(|_| invalid())?;
    if format!("POINT ({x} {y})") != s {
        return Err(invalid());
    }
    Ok((x, y))
}

fn point<'a>(
    arg: &'a Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, &'a Value), Refusal> {
    let cast = &arg["cast"];
    understood(cast, "cast", &["this", "to"])?;
    let to = &cast["to"];
    if !matches!(to["data_type"].as_str(), Some("geometry"))
        || !to["srid"].is_null()
        || !to["subtype"].is_null()
    {
        return Err(invalid());
    }
    let source = &cast["this"];
    for s in texts(source, input).ok_or_else(invalid)? {
        coordinates(s)?;
    }
    Ok((expression(source, input, log)?.0, source))
}

pub(super) fn point_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = matches!(node["cast"]["to"]["data_type"].as_str(), Some("var_char"));
    let value = if text { &node["cast"]["this"] } else { node };
    let extent = |a: &Value, b: &Value| {
        if a["cast"]["to"]["crs"] != b["cast"]["to"]["crs"] {
            return Err(invalid());
        }
        let left = point(a, input, log)?.0;
        let right = point(b, input, log)?.0;
        Ok(Some((format!("({left} = {right})"), DuckdbType::Boolean)))
    };
    if let Some(op) = node.get("operator")
        && matches!(op["operator"]["var"]["this"].as_str(), Some("&&"))
        && matches!(
            op["this"]["cast"]["to"]["data_type"].as_str(),
            Some("geometry")
        )
    {
        let _rule = log.rule(CAST_RULE);
        understood(op, "operator", &["this", "operator", "expression"])?;
        return extent(&op["this"], &op["expression"]);
    }
    let call = &value["function"];
    if !call["name"]
        .as_str()
        .is_some_and(|s| s.to_ascii_lowercase().starts_with("st_"))
    {
        return Ok(None);
    }
    let _rule = log.rule(CAST_RULE);
    if text {
        understood(&node["cast"], "cast", &["this", "to"])?;
    }
    let (op, args) = scalar(call)?;
    if let ("st_intersects_extent", [a, b], false) = (op.as_str(), args, text) {
        return extent(a, b);
    }
    let [arg] = args else { return Ok(None) };
    let (base, crs) = if let Some(inner) = arg.get("function") {
        match scalar(inner)? {
            (name, [g, c])
                if matches!(name.as_str(), "st_setcrs") && matches!(literal(c)?, "OGC:CRS84") =>
            {
                (g, Some(literal(c)?))
            }
            (name, [encoded]) if matches!(op.as_str(), "st_astext" | "st_aswkt") => {
                let (encode, [g]) = scalar(&encoded["function"])? else {
                    return Err(invalid());
                };
                if !matches!(
                    (name.as_str(), encode.as_str()),
                    ("st_geomfromwkb", "st_aswkb") | ("st_geomfromgeojson", "st_asgeojson")
                ) {
                    return Err(invalid());
                }
                (g, None)
            }
            _ => return Ok(None),
        }
    } else {
        (arg, arg["cast"]["to"]["crs"].as_str())
    };
    let (sql, source) = point(base, input, log)?;
    let result = match (op.as_str(), text) {
        ("st_astext" | "st_aswkt", false) => (sql, DuckdbType::Varchar),
        ("st_crs", false) if matches!(crs, Some("OGC:CRS84")) => (
            string_literal(crs.ok_or_else(invalid)?),
            DuckdbType::Varchar,
        ),
        ("st_aswkb", false) | ("st_asgeojson", true) => {
            let mut cases = format!("CASE {sql}");
            let points = texts(source, input).ok_or_else(invalid)?;
            if points.is_empty() {
                return Err(invalid());
            }
            for s in points {
                let (x, y) = coordinates(s)?;
                let output = if text {
                    string_literal(&format!(
                        r#"{{"type":"Point","coordinates":[{x}.0,{y}.0]}}"#
                    ))
                } else {
                    let bytes = [f64::from(x).to_le_bytes(), f64::from(y).to_le_bytes()].concat();
                    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                    format!("UNHEX('0101000000{hex}')")
                };
                cases.push_str(&format!(" WHEN {} THEN {output}", string_literal(s)));
            }
            (
                format!("{cases} END"),
                if text {
                    DuckdbType::Varchar
                } else {
                    DuckdbType::Blob
                },
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}
