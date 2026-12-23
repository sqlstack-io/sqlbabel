//! DuckDB numeric functions over a ClickHouse input.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, typed, unsupported,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// A known integer literal argument, such as a rounding precision.
fn known_int(node: &Value, log: &ProvenanceLog) -> Result<i128, Refusal> {
    match literal(node, log).map(|value| value.constant) {
        Ok(Some(Constant::Int(n))) => Ok(n),
        _ => Err(unsupported("precision")),
    }
}

/// Whether some known value of an integer argument of `bits` bits is its type's minimum, whose absolute value DuckDB rejects.
fn holds_minimum(
    node: &Value,
    bits: u8,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<bool, Refusal> {
    let minimum = -(1_i128 << (bits - 1));
    Ok(input.values(node, log)?.iter().any(|value| match value {
        Constant::Int(n) => *n == minimum,
        Constant::Null => false,
        _ => true,
    }))
}

/// The sign of `x` as -1, 0 or 1, NULL for NULL and 0 for NaN as DuckDB writes it; ClickHouse's sign reads some DOUBLEs between -1 and 1 as 0.
fn signum(x: &str) -> String {
    format!("toInt8(({x} > 0) - ({x} < 0))")
}

/// DuckDB's `round(x)` of a DOUBLE: C's round, half away from zero, exact since `x - trunc(x)` is.
fn rounded_double(x: &str) -> String {
    format!(
        "if(abs({x} - trunc({x})) >= 0.5, trunc({x}) + {}, trunc({x}))",
        signum(x)
    )
}

/// DuckDB's abs, sign, ceil, floor, trunc and round over integers, DOUBLEs and DECIMALs: integer abs keeps its signed type, ceil and floor of an integer give a DOUBLE, a DECIMAL's ceil, floor and trunc keep no fraction digits and its round keeps `min(n, scale)`, and a DOUBLE rounds only to whole numbers, where DuckDB computes no wider intermediate; `None` for any other call.
pub(crate) fn numeric_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let tiny = DuckdbType::Signed { bits: 8 };
    Ok(Some(match (name, args) {
        ("abs", [(x, ty @ DuckdbType::Signed { bits })]) => {
            if holds_minimum(&nodes[0], *bits, input, log)? {
                return Err(unsupported("abs overflow"));
            }
            (typed(&format!("abs({x})"), *ty)?, *ty)
        }
        ("abs", [(x, ty @ (DuckdbType::Double | DuckdbType::Decimal { .. }))]) => {
            (format!("abs({x})"), *ty)
        }
        (
            "sign",
            [(x, DuckdbType::Signed { .. } | DuckdbType::Decimal { .. } | DuckdbType::Double)],
        ) => (signum(x), tiny),
        ("ceil" | "ceiling" | "floor", [(x, DuckdbType::Signed { .. })]) => {
            (format!("toFloat64({x})"), DuckdbType::Double)
        }
        ("trunc" | "round", [(x, ty @ DuckdbType::Signed { .. })]) => (x.clone(), *ty),
        ("round", [(x, ty @ DuckdbType::Signed { .. }), _]) if known_int(&nodes[1], log)? >= 0 => {
            (x.clone(), *ty)
        }
        ("ceil" | "ceiling" | "floor" | "trunc", [(x, DuckdbType::Double)]) => {
            let func = if name.starts_with("ceil") {
                "ceil"
            } else {
                name
            };
            (format!("{func}({x})"), DuckdbType::Double)
        }
        ("round", [(x, DuckdbType::Double), rest @ ..])
            if rest.is_empty() || known_int(&nodes[1], log)? == 0 =>
        {
            (rounded_double(x), DuckdbType::Double)
        }
        (
            "ceil" | "ceiling" | "floor" | "trunc" | "round",
            [(x, DuckdbType::Decimal { precision, scale }), rest @ ..],
        ) if rest.len() <= usize::from(matches!(name, "round")) => {
            let digits = match rest {
                [] => 0,
                _ => known_int(&nodes[1], log)?,
            };
            if digits < 0 {
                return Err(unsupported("negative precision"));
            }
            let kept =
                u8::try_from(digits.min(i128::from(*scale))).map_err(|_| unsupported(name))?;
            let ty = DuckdbType::Decimal {
                precision: *precision,
                scale: kept,
            };
            let func = if name.starts_with("ceil") {
                "ceil"
            } else {
                name
            };
            let sql = if matches!(func, "round") {
                format!("round({x}, {kept})")
            } else {
                format!("{func}({x})")
            };
            (typed(&sql, ty)?, ty)
        }
        _ => return Ok(None),
    }))
}
