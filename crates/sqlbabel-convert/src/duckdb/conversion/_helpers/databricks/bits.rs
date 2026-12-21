//! Keep the width of a DuckDB BIT when projecting it as text.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, column, expression,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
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

/// A narrow signed value has the same sign bit through position 127 in HUGEINT.
fn wide_bits(node: &Value, input: &Input) -> Result<Option<String>, Refusal> {
    let op = &node["cast"]["this"]["paren"]["this"];
    let masked = op.get("bitwise_and").is_some();
    let shift = if masked {
        &op["bitwise_and"]["left"]["paren"]["this"]
    } else {
        op
    };
    let complement = op.get("sub").is_some();
    let operand = if complement {
        &op["sub"]["right"]
    } else {
        &shift["bitwise_right_shift"]["left"]
    };
    if operand["cast"]["to"]["data_type"].as_str() != Some("int128") {
        return Ok(None);
    }
    let Some(col) = operand["cast"]["this"].get("column") else {
        return Ok(None);
    };
    let (key, ty) = bound_column(col, input)?;
    if !matches!(ty, DuckdbType::Decimal { scale: 0, .. }) || !input.small_decimals.contains(&key) {
        return Ok(None);
    }
    let source = format!("CAST({} AS HUGEINT)", qualified(col)?);
    let x = format!("CAST(`{key}` AS BIGINT)");
    let (pattern, result) = if complement {
        (format!("-1 - {source}"), format!("-1L - {x}"))
    } else {
        let count = &shift["bitwise_right_shift"]["right"]["cast"]["this"];
        let (arg, n) = if let Some(c) = count.get("column") {
            let (name, ty) = bound_column(c, input)?;
            if !matches!(ty, DuckdbType::Decimal { scale: 0, .. }) {
                return Ok(None);
            }
            (qualified(c)?, format!("`{name}`"))
        } else if let Ok(v) = number(&count["cast"]["this"]) {
            (
                format!("CAST({v} AS DECIMAL({},0))", v.to_string().len()),
                v.to_string(),
            )
        } else {
            return Ok(None);
        };
        let pattern = format!("{source} >> CAST({arg} AS HUGEINT)");
        let result = format!(
            "CASE WHEN {x} IS NULL OR {n} IS NULL THEN NULL WHEN {n} < 0 OR {n} >= 128 THEN 0L WHEN {n} >= 63 THEN SHIFTRIGHT({x}, 63) ELSE SHIFTRIGHT({x}, CAST({n} AS INT)) END"
        );
        if masked {
            (format!("({pattern}) & 1"), format!("({result}) & 1L"))
        } else {
            (pattern, result)
        }
    };
    let cast = |s: &str| format!("CAST(({s}) AS DECIMAL(38,0))");
    Ok(matches_formula(node, &cast(&pattern))?.then(|| cast(&result)))
}

/// A whole nibble can move without narrowing the byte string to an integer.
fn blob_bits(node: &Value, input: &Input) -> Result<Option<String>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let body = &args[1]["lambda"]["body"]["case"]["else_"]["cast"];
    if body["to"]["data_type"].as_str() != Some("blob") {
        return Ok(None);
    }
    let Some(col) = args[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let (key, ty) = bound_column(col, input)?;
    if ty != DuckdbType::Blob {
        return Ok(None);
    }
    let hex = format!("HEX(`{key}`)");
    let shift = &body["this"]["paren"]["this"]["bitwise_right_shift"];
    let (op, result) = if let Ok(n) = number(&shift["right"]) {
        if n % 4 != 0 || n > i32::MAX as usize {
            return Ok(None);
        }
        (
            format!("b::BIT >> {n}"),
            format!(
                "LPAD(LEFT({hex}, GREATEST(0, LENGTH({hex}) - {})), LENGTH({hex}), '0')",
                n / 4
            ),
        )
    } else {
        (
            "~ b::BIT".to_owned(),
            format!("TRANSLATE({hex}, '0123456789ABCDEF', 'FEDCBA9876543210')"),
        )
    };
    let pattern = format!(
        "list_transform([{}], lambda b: CASE WHEN octet_length(b) = 0 THEN b ELSE ({op})::BLOB END)[1]",
        qualified(col)?
    );
    Ok(matches_formula(node, &pattern)?.then(|| format!("UNHEX({result})")))
}

pub(super) fn bit_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if let Some(sql) = wide_bits(node, input)? {
        let _rule = log.rule(BITWISE_RULE);
        return Ok(Some((
            sql,
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        )));
    }
    if let Some(sql) = blob_bits(node, input)? {
        let _rule = log.rule(BITWISE_RULE);
        return Ok(Some((sql, DuckdbType::Blob)));
    }
    bit_string(node, input, log)
}

fn bit_string(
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
