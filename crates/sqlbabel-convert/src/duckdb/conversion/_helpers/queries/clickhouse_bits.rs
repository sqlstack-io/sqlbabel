//! DuckDB's BIT strings as ClickHouse text of `0` and `1`, each known value checked as DuckDB reads it.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, node_kind, understood};
use crate::duckdb::conversion::constants::{BIT_TYPE_NAME, BITWISE_PREFIX, MAX_BIT_WORD};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// Whether a cast's target type is DuckDB's BIT.
pub(crate) fn is_bit(to: &Value) -> bool {
    to.get("data_type").and_then(Value::as_str) == Some(BIT_TYPE_NAME)
}

/// `CAST(x AS BIT)` of VARCHAR text whose every known value is non-empty `0` and `1`; DuckDB reads `''` as `0` and raises on other characters.
pub(crate) fn bit_cast(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(payload, "cast", &["this", "to"])?;
    let (sql, ty) = scalar(field(node, "this"), input, log)?;
    match ty {
        DuckdbType::Bit => Ok((sql, ty)),
        DuckdbType::Varchar => {
            texts(field(node, "this"), input, log)?;
            Ok((sql, DuckdbType::Bit))
        }
        _ => Err(unsupported("bit cast")),
    }
}

/// `&`, `|`, `~`, `<<` and `>>` over BIT, or `None` when the operand is no BIT.
pub(crate) fn bit_operator(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let bit = DuckdbType::Bit;
    if !kind.starts_with(BITWISE_PREFIX) {
        return Ok(None);
    }
    if let "bitwise_not" = kind {
        let this = field(understood(payload, kind, &["this"])?, "this");
        let (x, ty) = scalar(this, input, log)?;
        return Ok((ty == bit).then(|| (format!("translate({x}, '01', '10')"), bit)));
    }
    let pair = understood(payload, kind, &["left", "right"])?;
    let (a, b) = (field(pair, "left"), field(pair, "right"));
    let (x, ty) = scalar(a, input, log)?;
    if ty != bit {
        return Ok(None);
    }
    let sql = match kind {
        "bitwise_and" => bitwise("bitAnd", (a, b), input, log)?,
        "bitwise_or" => bitwise("bitOr", (a, b), input, log)?,
        "bitwise_left_shift" => {
            let n = shift(b, log)?;
            format!("substring(concat({x}, repeat('0', {n})), {})", n + 1)
        }
        "bitwise_right_shift" => {
            let n = shift(b, log)?;
            format!("substring(concat(repeat('0', {n}), {x}), 1, length({x}))")
        }
        _ => return Ok(None),
    };
    Ok(Some((sql, bit)))
}

/// A BIT function, `bit_length` of text, or `bitstring`; `None` for another call.
pub(crate) fn bit_call(
    name: &str,
    nodes: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let bit = DuckdbType::Bit;
    let int = DuckdbType::INTEGER;
    if !matches!(
        name,
        "bit_count"
            | "bit_length"
            | "length"
            | "octet_length"
            | "get_bit"
            | "set_bit"
            | "bit_position"
            | "xor"
            | "bitstring"
    ) {
        return Ok(None);
    }
    let Some(first) = nodes.first() else {
        return Ok(None);
    };
    let (s, ty) = scalar(first, input, log)?;
    Ok(Some(match (name, ty, nodes) {
        ("bit_length", DuckdbType::Varchar, [_]) => {
            (format!("toInt64(length({s}) * 8)"), DuckdbType::BIGINT)
        }
        ("bitstring", DuckdbType::Varchar, [_, width]) => {
            let n = index(width, log)?;
            if texts(first, input, log)?.iter().any(|t| t.len() > n) {
                return Err(unsupported("bitstring width"));
            }
            (format!("leftPad({s}, {n}, '0')"), bit)
        }
        (_, DuckdbType::Bit, _) => match (name, nodes) {
            ("bit_count", [_]) => (
                format!("toInt64(countSubstrings({s}, '1'))"),
                DuckdbType::BIGINT,
            ),
            ("bit_length" | "length", [_]) => (format!("toInt64(length({s}))"), DuckdbType::BIGINT),
            ("octet_length", [_]) => (
                format!("toInt64(intDiv(length({s}) + 7, 8))"),
                DuckdbType::BIGINT,
            ),
            ("get_bit", [_, at]) => {
                let i = within(first, at, input, log)?;
                (format!("toInt32(substring({s}, {}, 1))", i + 1), int)
            }
            ("set_bit", [_, at, value]) => {
                let i = within(first, at, input, log)?;
                let v = index(value, log)?;
                if v > 1 {
                    return Err(unsupported("set_bit value"));
                }
                (
                    format!(
                        "concat(substring({s}, 1, {i}), '{v}', substring({s}, {}))",
                        i + 2
                    ),
                    bit,
                )
            }
            ("bit_position", [_, hay]) => {
                let (h, other) = scalar(hay, input, log)?;
                if other != bit {
                    return Err(unsupported(name));
                }
                (format!("toInt32(position({h}, {s}))"), int)
            }
            ("xor", [a, b]) => (bitwise("bitXor", (a, b), input, log)?, bit),
            _ => return Err(unsupported(name)),
        },
        _ => return Ok(None),
    }))
}

/// `bit_and`, `bit_or` and `bit_xor` over a BIT, or `bitstring_agg` of integers, as a 64-bit word's last bits; `None` for another aggregate.
pub(crate) fn bit_aggregate(
    name: &str,
    nodes: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let (word, width) = match (name, nodes) {
        ("bit_and" | "bit_or" | "bit_xor", [arg]) => {
            let (x, ty) = scalar(arg, input, log)?;
            if ty != DuckdbType::Bit {
                return Ok(None);
            }
            let width = same_length(&[arg], input, log)?;
            let func = match name {
                "bit_and" => "groupBitAndOrNull",
                "bit_or" => "groupBitOrOrNull",
                _ => "groupBitXorOrNull",
            };
            (
                format!("{func}(reinterpretAsUInt64(reverse(unbin({x}))))"),
                width,
            )
        }
        ("bitstring_agg", [arg, low, high]) => {
            let (x, ty) = scalar(arg, input, log)?;
            let (DuckdbType::Signed { .. }, Some(Constant::Int(low)), Some(Constant::Int(high))) = (
                ty,
                literal(low, log)?.constant,
                literal(high, log)?.constant,
            ) else {
                return Err(unsupported(name));
            };
            let inside = input
                .values(arg, log)?
                .into_iter()
                .all(|value| match value {
                    Constant::Int(n) => (low..=high).contains(&n),
                    Constant::Null => true,
                    _ => false,
                });
            let width = usize::try_from(high - low + 1).unwrap_or(usize::MAX);
            if !inside || low > high {
                return Err(unsupported("bitstring_agg range"));
            }
            (
                format!("groupBitOrOrNull(bitShiftLeft(toUInt64(1), toUInt64({high} - {x})))"),
                width,
            )
        }
        _ => return Ok(None),
    };
    if width == 0 || width > MAX_BIT_WORD {
        return Err(unsupported("bit width"));
    }
    Ok(Some((
        format!("right(leftPad(bin({word}), {MAX_BIT_WORD}, '0'), {width})"),
        DuckdbType::Bit,
    )))
}

/// The ClickHouse SQL applying `func` to each pair of bits of two BITs whose known values all have one length, as DuckDB requires.
fn bitwise(
    func: &str,
    (a, b): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (x, p) = scalar(a, input, log)?;
    let (y, q) = scalar(b, input, log)?;
    if p != DuckdbType::Bit || q != DuckdbType::Bit {
        return Err(unsupported("bit operand"));
    }
    same_length(&[a, b], input, log)?;
    Ok(format!(
        "if({x} IS NULL OR {y} IS NULL, NULL, arrayStringConcat(arrayMap((l, r) -> toString({func}(toUInt8(l), toUInt8(r))), splitByString('', assumeNotNull({x})), splitByString('', assumeNotNull({y})))))"
    ))
}

/// The one length every known value of `nodes` has.
fn same_length(nodes: &[&Value], input: &Input, log: &ProvenanceLog) -> Result<usize, Refusal> {
    let mut lengths: Vec<usize> = Vec::new();
    for node in nodes {
        lengths.extend(texts(node, input, log)?.iter().map(String::len));
    }
    match lengths.split_first() {
        Some((first, rest)) if rest.iter().all(|n| n == first) => Ok(*first),
        _ => Err(unsupported("bit lengths")),
    }
}

/// A known index into a BIT, below every known value's length, as DuckDB requires.
fn within(bits: &Value, at: &Value, input: &Input, log: &ProvenanceLog) -> Result<usize, Refusal> {
    let i = index(at, log)?;
    if texts(bits, input, log)?.iter().any(|t| t.len() <= i) {
        return Err(unsupported("bit index"));
    }
    Ok(i)
}

/// A known shift count, refused when negative.
fn shift(node: &Value, log: &ProvenanceLog) -> Result<usize, Refusal> {
    index(node, log)
}

/// A known non-negative integer literal.
fn index(node: &Value, log: &ProvenanceLog) -> Result<usize, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Int(n)) => usize::try_from(n).map_err(|_| unsupported("bit index")),
        _ => Err(unsupported("bit index")),
    }
}

/// The non-NULL known values of a BIT expression: VARCHAR text, or a cast of it to BIT, each non-empty `0` and `1`.
fn texts(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Vec<String>, Refusal> {
    let mut inner = node;
    loop {
        inner = match node_kind(inner) {
            Some(("cast", payload)) if is_bit(&payload["to"]) => &payload["this"],
            Some(("paren", payload)) => &payload["this"],
            Some(("cast", _)) => return Err(unsupported("bit value")),
            _ => break,
        };
    }
    let mut out: Vec<String> = Vec::new();
    for value in input.values(inner, log)? {
        match value {
            Constant::Null => {}
            Constant::Text(text) if !text.is_empty() && text.bytes().all(bit_digit) => {
                out.push(text)
            }
            _ => return Err(unsupported("bit text")),
        }
    }
    Ok(out)
}

/// Whether `b` is a binary digit.
fn bit_digit(b: u8) -> bool {
    matches!(b, b'0' | b'1')
}
