//! DuckDB numeric functions over a ClickHouse input.

use std::num::FpCategory;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::tree::{field, refused, understood};
use crate::duckdb::conversion::constants::{
    CLICKHOUSE_DECIMAL_OPERAND_PRECISION, CLICKHOUSE_DECIMAL_PRECISION, DOUBLE_ONE, DOUBLE_ZERO,
    EXACT_DOUBLE_LIMIT, EXACT_DOUBLE_SCALE, GAMMA_LIMIT, INEXACT_MATH, MAX_DECIMAL_PRECISION,
};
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

/// A computed integer cast to `DECIMAL(precision, scale)`, raising where its whole digits overflow as DuckDB's cast does; ClickHouse's own cast keeps a value past a decimal's precision.
pub(crate) fn integer_decimal(sql: &str, precision: u8, scale: u8) -> Result<String, Refusal> {
    let whole = precision
        .checked_sub(scale)
        .filter(|digits| *digits <= MAX_DECIMAL_PRECISION)
        .ok_or_else(|| unsupported("cast"))?;
    let bound = 10_u128.pow(u32::from(whole));
    let limit = if whole > CLICKHOUSE_DECIMAL_OPERAND_PRECISION {
        format!("toUInt128('{bound}')")
    } else {
        bound.to_string()
    };
    Ok(format!(
        "if(throwIf(abs(toInt128({sql})) >= {limit}, 'Could not cast value to DECIMAL({precision},{scale})') = 0, toDecimal128({sql}, {scale}), NULL)"
    ))
}

/// Whether DuckDB compares a DECIMAL with an integer or another DECIMAL exactly, as ClickHouse does: the wider integral part and the larger scale fit DuckDB's 38 digits, past which DuckDB compares in DOUBLE.
pub(crate) fn exact_decimal_comparison(a: DuckdbType, b: DuckdbType) -> bool {
    const INTEGER_DIGITS: [(u8, u8); 4] = [(8, 3), (16, 5), (32, 10), (64, 19)];
    let parts = |ty| match ty {
        DuckdbType::Decimal { precision, scale } => Some((precision - scale, scale)),
        DuckdbType::Signed { bits } => INTEGER_DIGITS
            .iter()
            .find(|(width, _)| *width == bits)
            .map(|(_, digits)| (*digits, 0)),
        _ => None,
    };
    let decimal =
        matches!(a, DuckdbType::Decimal { .. }) || matches!(b, DuckdbType::Decimal { .. });
    match (parts(a), parts(b)) {
        (Some((x, s)), Some((y, t))) if decimal => x.max(y) + s.max(t) <= MAX_DECIMAL_PRECISION,
        _ => false,
    }
}

/// Whether `x` is NaN, an infinity or negative zero, each of which DuckDB's math functions and their ClickHouse counterparts carry through alike; NaN's spelling differs, but the readers take both as NaN.
fn special(x: f64) -> bool {
    !x.is_finite() || (x == DOUBLE_ZERO && x.is_sign_negative())
}

/// Whether some known input cell is NaN or infinite, the only source of a NaN that a function computes, whose sign the engines set differently; the finite domains refuse the rest.
fn holds_non_finite(input: &Input) -> bool {
    if input_open() {
        return true;
    }
    input
        .rows
        .iter()
        .flatten()
        .any(|cell| matches!(cell.constant, Some(Constant::Double(x)) if !x.is_finite()))
}

/// Whether a known DOUBLE argument is in a function's finite domain.
type Domain = fn(f64) -> bool;

/// The ClickHouse function computing a one-argument DuckDB math function bit for bit, and whether a known DOUBLE argument is in the domain DuckDB answers with a finite number.
fn math(name: &str) -> Option<(&'static str, Domain)> {
    let any: Domain = |x| x.is_finite();
    Some(match name {
        "sqrt" => ("sqrt", |x| x >= DOUBLE_ZERO && x.is_finite()),
        "log" | "log10" => ("log10", |x| x > DOUBLE_ZERO && x.is_finite()),
        "log2" => ("log2", |x| x > DOUBLE_ZERO && x.is_finite()),
        "sin" => ("sin", any),
        "cos" => ("cos", any),
        "tan" => ("tan", any),
        "atan" => ("atan", any),
        "asinh" => ("asinh", any),
        "radians" => ("radians", any),
        "asin" => ("asin", |x| x.abs() <= DOUBLE_ONE),
        "acos" => ("acos", |x| x.abs() <= DOUBLE_ONE),
        "atanh" => ("atanh", |x| x.abs() < DOUBLE_ONE),
        "acosh" => ("acosh", |x| x >= DOUBLE_ONE && x.is_finite()),
        "sinh" => ("sinh", |x| x.sinh().is_finite()),
        "cosh" => ("cosh", |x| x.cosh().is_finite()),
        "degrees" => ("degrees", |x| x.to_degrees().is_finite()),
        "lgamma" => ("lgamma", |x| x > DOUBLE_ZERO && x.is_finite()),
        "gamma" => ("tgamma", |x| x > DOUBLE_ZERO && x < GAMMA_LIMIT),
        _ => return None,
    })
}

/// DuckDB's one- and two-argument math functions over numbers read as DOUBLE, each refused for a known argument outside its finite domain; `None` for any other call.
fn math_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if matches!(name, "exp" | "ln" | "cbrt" | "tanh" | "fmod") {
        return Err(refused(name, INEXACT_MATH.to_owned()));
    }
    if math(name).is_none() && !matches!(name, "atan2" | "cot" | "fdiv" | "even") {
        return Ok(None);
    }
    let mut known: Vec<Vec<Option<f64>>> = Vec::new();
    let mut reals: Vec<String> = Vec::new();
    for ((sql, ty), node) in args.iter().zip(nodes) {
        if !matches!(
            ty,
            DuckdbType::Signed { .. } | DuckdbType::Double | DuckdbType::Decimal { .. }
        ) {
            return Ok(None);
        }
        let values = input.values(node, log)?;
        known.push(
            values
                .iter()
                .map(|v| real(v, *ty))
                .collect::<Result<Vec<_>, _>>()?,
        );
        reals.push(if *ty == DuckdbType::Double {
            sql.clone()
        } else {
            format!("toFloat64({sql})")
        });
    }
    let count = known.first().map_or(0, Vec::len);
    let mut complete: Vec<Option<Vec<f64>>> = vec![Some(Vec::new()); count];
    for column in &known {
        for (row, value) in complete.iter_mut().zip(column) {
            match (row.as_mut(), value) {
                (Some(cells), Some(value)) => cells.push(*value),
                _ => *row = None,
            }
        }
    }
    let rows = |test: &dyn Fn(&[f64]) -> bool| complete.iter().flatten().all(|row| test(row));
    let (sql, domain) = match (name, reals.as_slice()) {
        (_, [x]) if let Some((func, test)) = math(name) => (
            format!("{func}({x})"),
            rows(&|r: &[f64]| {
                test(r[0])
                    || (special(r[0]) && !(matches!(name, "lgamma") && r[0] == f64::NEG_INFINITY))
            }),
        ),
        ("atan2", [y, x]) => (
            format!("atan2({y}, {x})"),
            rows(&|r: &[f64]| !r.iter().all(|v| special(*v))),
        ),
        ("cot", [x]) => (
            format!("divide(1, tan({x}))"),
            rows(&|r: &[f64]| (DOUBLE_ONE / r[0].tan()).is_finite() || special(r[0])),
        ),
        ("log", [b, x]) => (
            format!("divide(log10({x}), log10({b}))"),
            rows(&|r: &[f64]| {
                r[0] > DOUBLE_ZERO
                    && r[1] > DOUBLE_ZERO
                    && (r[1].log10() / r[0].log10()).is_finite()
            }),
        ),
        ("fdiv", [x, y]) => (
            format!("floor(divide({x}, {y}))"),
            rows(&|r: &[f64]| {
                (r[0] / r[1]).is_finite()
                    || (special(r[0]) && r[1].is_finite() && r[1] != DOUBLE_ZERO)
            }),
        ),
        ("even", [x]) => (
            format!("if({x} < 0, -(ceil(-{x}) + (ceil(-{x}) % 2)), ceil({x}) + (ceil({x}) % 2))"),
            rows(&|r: &[f64]| {
                !r[0].is_infinite() && !(r[0] == DOUBLE_ZERO && r[0].is_sign_negative())
            }),
        ),
        _ => return Ok(None),
    };
    if !domain {
        return Err(unsupported("math domain"));
    }
    Ok(Some((typed(&sql, DuckdbType::Double)?, DuckdbType::Double)))
}

/// `n` units of `from` decimal places rescaled to `to`, rounding half away from zero as DuckDB's casts do.
fn rescaled(n: i128, from: u8, to: u8) -> Option<i128> {
    if to >= from {
        return n.checked_mul(10_i128.checked_pow(u32::from(to - from))?);
    }
    let unit = 10_i128.checked_pow(u32::from(from - to))?;
    let (quotient, remainder) = (n / unit, n % unit);
    Some(if remainder.abs() * 2 >= unit {
        quotient + n.signum()
    } else {
        quotient
    })
}

/// DuckDB's casts between integers, DOUBLEs and DECIMALs that ClickHouse's truncating casts reach after rounding: a DOUBLE rounds half to even and a DECIMAL half away from zero, and every known value must fit the target. A DECIMAL to DOUBLE cast reads each known value exactly, as one division of exact operands in both engines. A DOUBLE to DECIMAL cast stays refused, since DuckDB rounds the scaled DOUBLE; `None` for any other pair.
pub(crate) fn numeric_cast(
    (x, ty): (&str, DuckdbType),
    dest: DuckdbType,
    values: &[Constant],
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let fits = |n: Option<i128>| match (n, dest) {
        (Some(n), DuckdbType::Signed { bits }) => {
            let limit = 1_i128 << (bits - 1);
            (-limit..limit).contains(&n)
        }
        (Some(n), DuckdbType::Decimal { precision, .. }) => {
            n.unsigned_abs() < 10_u128.pow(u32::from(precision))
        }
        _ => false,
    };
    let sql = match (ty, dest) {
        (DuckdbType::Signed { .. }, DuckdbType::Double) => format!("toFloat64({x})"),
        (DuckdbType::Decimal { .. }, DuckdbType::Double) => {
            for value in values {
                real(value, ty)?;
            }
            format!("toFloat64({x})")
        }
        (DuckdbType::Double, DuckdbType::Signed { bits }) => {
            let limit = (1_i128 << (bits - 1)) as f64;
            for value in values {
                if let Constant::Double(f) = value
                    && !(-limit..limit).contains(&f.round_ties_even())
                {
                    return Err(unsupported("cast range"));
                }
            }
            format!("roundBankers({x}, 0)")
        }
        (DuckdbType::Decimal { .. }, DuckdbType::Signed { .. } | DuckdbType::Decimal { .. })
        | (DuckdbType::Signed { .. }, DuckdbType::Decimal { .. }) => {
            let from = match ty {
                DuckdbType::Decimal { scale, .. } => scale,
                _ => 0,
            };
            let to = match dest {
                DuckdbType::Decimal { scale, .. } => scale,
                _ => 0,
            };
            for value in values {
                let n = match value {
                    Constant::Null => continue,
                    Constant::Int(n) | Constant::Decimal(n) => *n,
                    _ => return Err(unsupported("cast")),
                };
                if !fits(rescaled(n, from, to)) {
                    return Err(unsupported("cast range"));
                }
            }
            if to < from {
                format!("round({x}, {to})")
            } else {
                x.to_owned()
            }
        }
        _ => return Ok(None),
    };
    Ok(Some((typed(&sql, dest)?, dest)))
}

/// Whether `x` is a whole number.
fn whole(x: f64) -> bool {
    x.fract().classify() == FpCategory::Zero
}

/// A known operand as the DOUBLE DuckDB computes with; `None` for NULL.
fn real(value: &Constant, ty: DuckdbType) -> Result<Option<f64>, Refusal> {
    Ok(match (value, ty) {
        (Constant::Null, _) => None,
        (Constant::Int(n), _) => Some(*n as f64),
        (Constant::Double(x), _) => Some(*x),
        (Constant::Decimal(n), DuckdbType::Decimal { scale, .. })
            if (*n as f64).abs() < EXACT_DOUBLE_LIMIT && scale <= EXACT_DOUBLE_SCALE =>
        {
            Some(*n as f64 / 10_f64.powi(i32::from(scale)))
        }
        _ => return Err(unsupported("operand")),
    })
}

/// DuckDB arithmetic computed in DOUBLE: any operation with a DOUBLE operand, `/` and `**` of integers and DOUBLEs, and `//` of DOUBLEs, which DuckDB divides without truncating. Each is one correctly rounded operation in both engines, except where ClickHouse rounds otherwise: a DOUBLE remainder, a DECIMAL quotient or a DECIMAL beyond 2^53 units read as DOUBLE, and a power other than an exact one of whole numbers. Every known pair must give a finite result, since DuckDB and ClickHouse spell NaN differently and a zero divisor gives no number.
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
    let decimal = |ty| matches!(ty, DuckdbType::Decimal { .. });
    if !number(a)
        || !number(b)
        || matches!(func, "modulo")
        || ((decimal(a) || decimal(b)) && matches!(func, "divide" | "pow"))
    {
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
        if matches!(func, "pow")
            && !(whole(p) && whole(q) && q.is_sign_positive() && result.abs() < EXACT_DOUBLE_LIMIT)
        {
            return Err(unsupported("inexact power"));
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
fn shift_guard(left: bool, bits: u8, pairs: &[(Constant, Constant)]) -> Result<(), Refusal> {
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

/// Refuse what ClickHouse's gcd and lcm raise for, beside the NULL rows it computes over their stored zeros, and DuckDB answers or raises differently for: a zero, which ClickHouse divides by, a BIGINT minimum, and a pair whose product leaves BIGINT, past which ClickHouse reports an intermediate overflow, which also bounds the lcm.
fn common_factor_guard(pairs: &[(Constant, Constant)]) -> Result<(), Refusal> {
    let limit = 1_i128 << 63;
    for pair in pairs {
        let (x, y) = match pair {
            (Constant::Null, _) | (_, Constant::Null) => continue,
            (Constant::Int(x), Constant::Int(y)) => (*x, *y),
            _ => return Err(unsupported("common factor")),
        };
        if x == 0 || y == 0 || x <= -limit || y <= -limit || (x * y).abs() >= limit {
            return Err(unsupported("common factor range"));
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
    if p == DuckdbType::Hugeint && matches!(q, DuckdbType::Hugeint | DuckdbType::Signed { .. }) {
        let sql = match kind {
            "bitwise_and" => format!("bitAnd({x}, toInt128({y}))"),
            "bitwise_right_shift" => {
                let Some(Constant::Int(n @ 0..=127)) = literal(b, log)?.constant else {
                    return Err(unsupported(kind));
                };
                format!("bitShiftRight({x}, {n})")
            }
            _ => return Err(unsupported(kind)),
        };
        return Ok((sql, p));
    }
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
            if *precision > CLICKHOUSE_DECIMAL_PRECISION && kept < *scale {
                return Err(unsupported(name));
            }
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
            let ty = args
                .iter()
                .try_fold(*first, |ty, (_, next)| match (ty, *next) {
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
        ("signbit", [(_, DuckdbType::Double)])
            if nodes[0].get("column").is_none()
                && literal(&nodes[0], log).is_err()
                && holds_non_finite(input) =>
        {
            return Err(unsupported("sign of a computed NaN"));
        }
        ("signbit", [(x, DuckdbType::Double)]) => (
            format!("toBool(bitShiftRight(reinterpretAsUInt64({x}), 63))"),
            DuckdbType::Boolean,
        ),
        ("isnan" | "isinf" | "isfinite", [(x, DuckdbType::Double)]) => {
            let func = match name {
                "isnan" => "isNaN",
                "isinf" => "isInfinite",
                _ => "isFinite",
            };
            (format!("toBool({func}({x}))"), DuckdbType::Boolean)
        }
        ("pi", []) => ("pi()".to_owned(), DuckdbType::Double),
        ("bit_count", [(x, DuckdbType::Signed { .. })]) => (format!("toInt8(bitCount({x}))"), tiny),
        (
            "gcd" | "greatest_common_divisor" | "lcm" | "least_common_multiple",
            [
                (x, DuckdbType::Signed { .. }),
                (y, DuckdbType::Signed { .. }),
            ],
        ) => {
            common_factor_guard(&pairs(&nodes[0], &nodes[1], input, log)?)?;
            let func = if name.starts_with('l') { "lcm" } else { "gcd" };
            let ty = DuckdbType::BIGINT;
            let sql = format!(
                "if({x} IS NULL OR {y} IS NULL, NULL, {func}(ifNull(toInt64({x}), 1), ifNull(toInt64({y}), 1)))"
            );
            (typed(&sql, ty)?, ty)
        }
        ("round_even" | "roundbankers", [(x, DuckdbType::Double), _])
            if known_int(&nodes[1], log)? == 0 =>
        {
            (format!("roundBankers({x}, 0)"), DuckdbType::Double)
        }
        ("round_even" | "roundbankers", [(x, DuckdbType::Decimal { precision, scale }), _]) => {
            let digits = known_int(&nodes[1], log)?;
            if digits < 0 {
                return Err(unsupported("negative precision"));
            }
            let kept =
                u8::try_from(digits.min(i128::from(*scale))).map_err(|_| unsupported(name))?;
            if *precision > CLICKHOUSE_DECIMAL_PRECISION && kept < *scale {
                return Err(unsupported(name));
            }
            let ty = DuckdbType::Decimal {
                precision: *precision,
                scale: kept,
            };
            (typed(&format!("roundBankers({x}, {kept})"), ty)?, ty)
        }
        _ => return math_call(name, (args, nodes), input, log),
    }))
}
