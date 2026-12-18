//! Keep the width of a DuckDB BIT when projecting it as text.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{node_kind, outside, understood};
use crate::duckdb::conversion::constants::BITWISE_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "cast",
        "BIT operations require equal, proven widths of 1 to 63 binary digits and in-range indexes"
            .to_owned(),
    )
}

fn binary(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<(String, usize), Refusal> {
    let values = if let Some(col) = node.get("column") {
        let (key, _) = column(col, &input.columns)?;
        let (_, strings) = input
            .text_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)?;
        strings.iter().map(String::as_str).collect::<Vec<_>>()
    } else {
        vec![literal(node)?]
    };
    let width = values.first().ok_or_else(invalid)?.len();
    let digit = |b| matches!(b, b'0' | b'1');
    if !(1..=63).contains(&width)
        || !values
            .iter()
            .all(|v| v.len() == width && v.bytes().all(digit))
    {
        return Err(invalid());
    }
    let (sql, ty) = expression(node, input, log)?;
    if ty != DuckdbType::Varchar {
        return Err(invalid());
    }
    Ok((sql, width))
}

fn number(node: &Value) -> Result<usize, Refusal> {
    let value = &node["literal"];
    if !matches!(value["literal_type"].as_str(), Some("number")) {
        return Err(invalid());
    }
    value["value"]
        .as_str()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())
}

pub(super) fn bit_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = matches!(node["cast"]["to"]["data_type"].as_str(), Some("var_char"));
    let value = if text { &node["cast"]["this"] } else { node };
    let value = value.get("paren").map_or(value, |p| &p["this"]);
    let Some((kind, payload)) = node_kind(value) else {
        return Ok(None);
    };
    if text
        && payload["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("bitstring_agg"))
    {
        let _rule = log.rule(BITWISE_RULE);
        understood(&node["cast"], "cast", &["this", "to"])?;
        let (_, [arg, lo, hi]) = scalar(payload)? else {
            return Err(invalid());
        };
        let (lo, hi) = (number(lo)?, number(hi)?);
        let (key, ty) = column(&arg["column"], &input.columns)?;
        let (_, values) = input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)?;
        if ty != DuckdbType::INTEGER
            || hi > i32::MAX as usize
            || hi < lo
            || hi - lo >= i64::BITS as usize - 1
            || !values
                .iter()
                .flatten()
                .all(|n| (lo as f64..=hi as f64).contains(n))
        {
            return Err(outside(
                "bitstring_agg",
                "bit positions must stay within the declared integer range of at most 63 bits"
                    .to_owned(),
            ));
        }
        let width = hi - lo + 1;
        return Ok(Some((
            format!("LPAD(BIN(BIT_OR(SHIFTLEFT(1L, {hi} - `{key}`))), {width}, '0')"),
            DuckdbType::Varchar,
        )));
    }
    let is_bit = |n: &Value| matches!(n["cast"]["to"]["data_type"].as_str(), Some("bit"));
    if !is_bit(value)
        && !is_bit(&payload["left"])
        && !is_bit(&payload["this"])
        && !is_bit(&payload["args"][0])
        && !matches!(payload["name"].as_str(), Some(n) if n.eq_ignore_ascii_case("bitstring"))
    {
        return Ok(None);
    }
    let _rule = log.rule(BITWISE_RULE);
    if text {
        understood(&node["cast"], "cast", &["this", "to"])?;
    }
    let bits = |arg: &Value| {
        if !is_bit(arg) {
            return Err(invalid());
        }
        understood(&arg["cast"], "cast", &["this", "to"])?;
        binary(&arg["cast"]["this"], input, log)
    };
    let int = |s: &str| format!("CAST(CONV({s}, 2, 10) AS BIGINT)");
    let padded = |s: String, w: usize| format!("LPAD(BIN({s}), {w}, '0')");
    let sql = match kind {
        "cast" if text && is_bit(value) => bits(value)?.0,
        "bitwise_not" if text => {
            understood(payload, kind, &["this"])?;
            format!("TRANSLATE({}, '01', '10')", bits(&payload["this"])?.0)
        }
        "bitwise_and" | "bitwise_or" | "bitwise_left_shift" | "bitwise_right_shift" if text => {
            understood(payload, kind, &["left", "right"])?;
            let (left, width) = bits(&payload["left"])?;
            let right = &payload["right"];
            let a = int(&left);
            let expr = if matches!(kind, "bitwise_and" | "bitwise_or") {
                let (b, other) = bits(right)?;
                if width != other {
                    return Err(invalid());
                }
                let op = if matches!(kind, "bitwise_and") {
                    "&"
                } else {
                    "|"
                };
                format!("{a} {op} {}", int(&b))
            } else {
                let shift = number(right)?;
                if shift >= width {
                    return Err(invalid());
                }
                if matches!(kind, "bitwise_left_shift") {
                    let mask = (1_u64 << width) - 1;
                    format!("SHIFTLEFT({a}, {shift}) & {mask}L")
                } else {
                    format!("SHIFTRIGHT({a}, {shift})")
                }
            };
            padded(expr, width)
        }
        "function" => {
            let (name, args) = scalar(payload)?;
            let Some(first) = args.first() else {
                return Err(invalid());
            };
            if text && matches!(name.as_str(), "bitstring") && matches!(args, [_, _]) {
                let (s, width) = binary(first, input, log)?;
                let size = number(&args[1])?;
                if !(width..=63).contains(&size) {
                    return Err(invalid());
                }
                return Ok(Some((
                    format!("LPAD({s}, {size}, '0')"),
                    DuckdbType::Varchar,
                )));
            }
            let (s, width) = bits(first)?;
            match (text, name.as_str(), &args[1..]) {
                (false, "bit_count", []) => {
                    return Ok(Some((
                        format!("CAST(LENGTH(REPLACE({s}, '0', '')) AS BIGINT)"),
                        DuckdbType::BIGINT,
                    )));
                }
                (false, "length" | "bit_length", []) => {
                    return Ok(Some((
                        format!("CAST(LENGTH({s}) AS BIGINT)"),
                        DuckdbType::BIGINT,
                    )));
                }
                (false, "octet_length", []) => {
                    return Ok(Some((
                        format!("CAST(CEIL(LENGTH({s}) / 8) AS BIGINT)"),
                        DuckdbType::BIGINT,
                    )));
                }
                (false, "bit_position", [haystack]) => {
                    return Ok(Some((
                        format!("INSTR({}, {s})", bits(haystack)?.0),
                        DuckdbType::INTEGER,
                    )));
                }
                (false, "get_bit", [idx]) if number(idx)? < width => {
                    return Ok(Some((
                        format!("CAST(SUBSTRING({s}, {}, 1) AS INT)", number(idx)? + 1),
                        DuckdbType::INTEGER,
                    )));
                }
                (true, "set_bit", [idx, bit]) if number(idx)? < width && number(bit)? <= 1 => {
                    format!("OVERLAY({s}, '{}', {}, 1)", number(bit)?, number(idx)? + 1)
                }
                (true, "bit_and" | "bit_or" | "bit_xor", []) => {
                    padded(format!("{}({})", name.to_uppercase(), int(&s)), width)
                }
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some((sql, DuckdbType::Varchar)))
}
