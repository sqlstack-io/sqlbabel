//! DuckDB numeric functions over a ClickHouse input.

use std::num::FpCategory;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, understood};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The wider of two signed integer types, which DuckDB gives integer arithmetic and bitwise operators.
pub(crate) fn wider(a: DuckdbType, b: DuckdbType) -> Option<DuckdbType> {
    match (a, b) {
        (DuckdbType::Signed { bits: x }, DuckdbType::Signed { bits: y }) => {
            Some(DuckdbType::Signed { bits: x.max(y) })
        }
        _ => None,
    }
}

/// A known operand as the DOUBLE DuckDB computes with; `None` for NULL.
fn real(value: &Constant, ty: DuckdbType) -> Result<Option<f64>, Refusal> {
    Ok(match (value, ty) {
        (Constant::Null, _) => None,
        (Constant::Int(n), _) => Some(*n as f64),
        (Constant::Double(x), _) => Some(*x),
        (Constant::Decimal(n), DuckdbType::Decimal { scale, .. }) => {
            Some(*n as f64 / 10_f64.powi(i32::from(scale)))
        }
        _ => return Err(unsupported("operand")),
    })
}

/// DuckDB arithmetic computed in DOUBLE: any operation with a DOUBLE operand, `/` and `**` of any numbers, and `//` of DOUBLEs, which DuckDB divides without truncating. Every known pair must give a finite result, since DuckDB and ClickHouse spell NaN differently and a zero divisor gives no number.
pub(crate) fn float_arithmetic(
    func: &str,
    (x, a): (&str, DuckdbType),
    (y, b): (&str, DuckdbType),
    pairs: &[(Constant, Constant)],
) -> Result<(String, DuckdbType), Refusal> {
    let number = |ty: DuckdbType| {
        matches!(
            ty,
            DuckdbType::Signed { .. } | DuckdbType::Double | DuckdbType::Decimal { .. }
        )
    };
    if !number(a) || !number(b) {
        return Err(unsupported(func));
    }
    for (p, q) in pairs {
        let (Some(p), Some(q)) = (real(p, a)?, real(q, b)?) else {
            continue;
        };
        if matches!(func, "divide" | "modulo") && q.classify() == FpCategory::Zero {
            return Err(unsupported("division by zero"));
        }
        let result = match func {
            "plus" => p + q,
            "minus" => p - q,
            "multiply" => p * q,
            "divide" => p / q,
            "modulo" => p % q,
            _ => p.powf(q),
        };
        if !result.is_finite() {
            return Err(unsupported("non-finite result"));
        }
    }
    let real = |sql: &str, ty| {
        if ty == DuckdbType::Double {
            sql.to_owned()
        } else {
            format!("toFloat64({sql})")
        }
    };
    let sql = format!("{func}({}, {})", real(x, a), real(y, b));
    Ok((typed(&sql, DuckdbType::Double)?, DuckdbType::Double))
}

/// The known values of both operands of a binary node, row by row.
fn pairs(
    a: &Value,
    b: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<(Constant, Constant)>, Refusal> {
    Ok(input
        .values(a, log)?
        .into_iter()
        .zip(input.values(b, log)?)
        .collect())
}

/// Refuse a shift whose result DuckDB raises for or gives where ClickHouse wraps: a left shift of a negative value, past the width or overflowing it, and any shift by a negative count or the whole width.
fn shift_guard(
    left: bool,
    bits: u8,
    pairs: &[(Constant, Constant)],
) -> Result<(), Refusal> {
    let max = (1_i128 << (bits - 1)) - 1;
    for pair in pairs {
        let (x, n) = match pair {
            (Constant::Null, _) | (_, Constant::Null) => continue,
            (Constant::Int(x), Constant::Int(n)) => (*x, *n),
            _ => return Err(unsupported("shift")),
        };
        if n < 0 || n >= i128::from(bits) || (left && (x < 0 || x > max >> n)) {
            return Err(unsupported("shift range"));
        }
    }
    Ok(())
}

/// DuckDB's unary `+` and `-`, `~` and the binary bitwise operators over signed integers: negation refuses the type's minimum, and shifts stay within the width.
pub(crate) fn numeric_operator(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if matches!(kind, "neg" | "pos" | "bitwise_not") {
        let this = field(understood(payload, kind, &["this"])?, "this");
        let (x, ty) = scalar(this, input, log)?;
        return match (kind, ty) {
            (
                "pos",
                DuckdbType::Signed { .. } | DuckdbType::Double | DuckdbType::Decimal { .. },
            ) => Ok((x, ty)),
            ("neg", DuckdbType::Signed { bits }) => {
                if holds_minimum(this, bits, input, log)? {
                    return Err(unsupported("integer overflow"));
                }
                Ok((typed(&format!("negate({x})"), ty)?, ty))
            }
            ("neg", DuckdbType::Double | DuckdbType::Decimal { .. }) => {
                Ok((typed(&format!("negate({x})"), ty)?, ty))
            }
            ("bitwise_not", DuckdbType::Signed { .. }) => {
                Ok((typed(&format!("bitNot({x})"), ty)?, ty))
            }
            _ => Err(unsupported(kind)),
        };
    }
    let pair = understood(payload, kind, &["left", "right"])?;
    let (a, b) = (field(pair, "left"), field(pair, "right"));
    let (x, p) = scalar(a, input, log)?;
    let (y, q) = scalar(b, input, log)?;
    let ty @ DuckdbType::Signed { bits } = wider(p, q).ok_or_else(|| unsupported(kind))? else {
        return Err(unsupported(kind));
    };
    let func = match kind {
        "bitwise_and" => "bitAnd",
        "bitwise_or" => "bitOr",
        "bitwise_left_shift" => {
            shift_guard(true, bits, &pairs(a, b, input, log)?)?;
            "bitShiftLeft"
        }
        "bitwise_right_shift" => {
            shift_guard(false, bits, &pairs(a, b, input, log)?)?;
            "bitShiftRight"
        }
        _ => return Err(unsupported(kind)),
    };
    Ok((typed(&format!("{func}({x}, {y})"), ty)?, ty))
}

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
        ("xor", [(x, p), (y, q)]) => {
            let ty = wider(*p, *q).ok_or_else(|| unsupported(name))?;
            (typed(&format!("bitXor({x}, {y})"), ty)?, ty)
        }
        ("greatest" | "least", [(_, first), _, ..]) => {
            let ty = args.iter().try_fold(*first, |ty, (_, next)| match (ty, *next) {
                (DuckdbType::Double, DuckdbType::Double) => Some(ty),
                (DuckdbType::Decimal { .. }, _) if ty == *next => Some(ty),
                _ => wider(ty, *next),
            });
            let Some(ty) = ty else {
                return Ok(None);
            };
            let items: Vec<&str> = args.iter().map(|(sql, _)| sql.as_str()).collect();
            (typed(&format!("{name}({})", items.join(", ")), ty)?, ty)
        }
        _ => return Ok(None),
    }))
}
