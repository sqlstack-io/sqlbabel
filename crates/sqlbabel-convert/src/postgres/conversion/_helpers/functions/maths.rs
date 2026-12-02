//! The number functions whose results DuckDB computes exactly as PostgreSQL does, its checks written out.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::postgres::conversion::_helpers::expressions::literals::{
    Decimal, double_constant, integer, quoted_text, typed, typed_number,
};
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, float_arithmetic, float_literal,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::typing::{as_numeric, wider_integer};
use crate::postgres::conversion::constants::{
    BYTES_LIMIT, DOUBLE_ZERO, MAX_DECIMAL_PRECISION, MAX_EXACT_FACTORIAL, MAX_FACTORIAL,
    NEGATIVE_FACTORIAL_ERROR, NEGATIVE_ROOT_ERROR, NUMERIC_OVERFLOW_ERROR, RADIANS_PER_DEGREE,
    ROUNDED_LIMIT, SIZE_UNITS, UNREAD_FACTORIAL_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The DOUBLE constant PostgreSQL's `RADIANS_PER_DEGREE` is.
fn radians_per_degree() -> Emitted {
    double_constant(RADIANS_PER_DEGREE.parse::<f64>().unwrap_or(0.0))
}

/// `degrees(x)`: `x / RADIANS_PER_DEGREE` in DOUBLE, raising on overflow as PostgreSQL's float division does.
pub(crate) fn degrees(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    let Ok(degrees) =
        float_arithmetic("/", (&x, &radians_per_degree()), PostgresType::Double, site)
    else {
        return None;
    };
    Some(degrees)
}

/// `radians(x)`: `x * RADIANS_PER_DEGREE` in DOUBLE, raising on underflow as PostgreSQL's float product does.
pub(crate) fn radians(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    let Ok(radians) =
        float_arithmetic("*", (&x, &radians_per_degree()), PostgresType::Double, site)
    else {
        return None;
    };
    Some(radians)
}

/// `sqrt(x)` and `|/ x` of a DOUBLE: correctly rounded in both engines, raising for a negative number.
pub(crate) fn sqrt(value: &Emitted) -> Option<Emitted> {
    let x = as_double(value)?;
    let error = format!(
        "CAST(error({}) AS DOUBLE)",
        quoted_text(&format!("{ARGUMENT_REJECTED}: {NEGATIVE_ROOT_ERROR}"))
    );
    let sql = match float_literal(&x) {
        Some(constant) if constant < DOUBLE_ZERO => error,
        Some(_) => format!("sqrt({})", x.sql),
        None => format!(
            "(CASE WHEN {x} < 0 THEN {error} ELSE sqrt({x}) END)",
            x = x.sql
        ),
    };
    Some(typed(sql, PostgresType::Double))
}

/// `ceil`, `floor`, `trunc` and one-argument `round`: DOUBLE in and out, `round` to even as C's `rint`; `numeric` in, scale 0 out, a digit more for a carry.
pub(crate) fn rounding(name: &str, value: &Emitted) -> Option<Emitted> {
    let function = match name {
        "ceil" | "ceiling" => "ceil",
        "floor" => "floor",
        "trunc" => "trunc",
        _ => "round",
    };
    match value.data_type {
        PostgresType::Numeric {
            precision, scale, ..
        } => {
            let whole = match scale {
                0 => precision,
                _ => (precision - scale + 1).min(MAX_DECIMAL_PRECISION),
            };
            let data_type = PostgresType::Numeric {
                precision: whole,
                scale: 0,
                declared: false,
            };
            Some(typed(
                format!(
                    "CAST({function}({}) AS {})",
                    value.sql,
                    data_type.duckdb_name()
                ),
                data_type,
            ))
        }
        _ => {
            let x = as_double(value)?;
            let sql = match function {
                "round" => format!("round_even({}, 0)", x.sql),
                other => format!("{other}({})", x.sql),
            };
            Some(typed(sql, PostgresType::Double))
        }
    }
}

/// `sign(x)`: -1, 0 or 1 in the argument's type, 0 for NaN and for either zero, as PostgreSQL's comparison chain gives.
pub(crate) fn sign(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        PostgresType::Numeric { .. } => {
            let data_type = PostgresType::Numeric {
                precision: 1,
                scale: 0,
                declared: false,
            };
            Some(typed(
                format!("CAST(sign({}) AS {})", value.sql, data_type.duckdb_name()),
                data_type,
            ))
        }
        _ => {
            let x = as_double(value)?;
            Some(typed(
                format!("CAST(sign({}) AS DOUBLE)", x.sql),
                PostgresType::Double,
            ))
        }
    }
}

/// `value` as a DOUBLE, as PostgreSQL's `float8` functions read their argument; `None` for a value no rule converts.
pub(crate) fn as_double(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        PostgresType::Double => Some(value.clone()),
        PostgresType::Null => Some(typed(
            "CAST(NULL AS DOUBLE)".to_owned(),
            PostgresType::Double,
        )),
        _ => match coerced(value, PostgresType::Double, "function") {
            Ok(sql) => Some(typed(sql, PostgresType::Double)),
            Err(_) => None,
        },
    }
}

/// `gcd(a, b)` and `lcm(a, b)`: integers in the wider type, never two smallints, which have no one overload; `numeric` scaled to whole numbers and back.
pub(crate) fn gcd_lcm(name: &str, left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let resolved = |value: &Emitted, other: &Emitted| match value.data_type {
        PostgresType::Null => other.data_type,
        data_type => data_type,
    };
    let (a_type, b_type) = (resolved(left, right), resolved(right, left));
    if let (Some(Literal::Number(a)), Some(Literal::Number(b))) = (&left.literal, &right.literal) {
        return folded_gcd_lcm(name, (a, b), wider_integer(a_type, b_type));
    }
    if let Some(wider) = wider_integer(a_type, b_type) {
        let wider = match wider {
            PostgresType::SmallInt if a_type == b_type => return None,
            PostgresType::SmallInt => PostgresType::Integer,
            other => other,
        };
        let (Ok(a), Ok(b)) = (coerced(left, wider, name), coerced(right, wider, name)) else {
            return None;
        };
        return Some(typed(
            format!("CAST({name}({a}, {b}) AS {})", wider.duckdb_name()),
            wider,
        ));
    }
    let ((a_precision, a_scale), (b_precision, b_scale)) =
        (as_numeric(a_type)?, as_numeric(b_type)?);
    if !(a_type.is_numeric() || b_type.is_numeric()) {
        return None;
    }
    let scale = a_scale.max(b_scale);
    let whole = |precision: u8, own: u8| precision - own + scale;
    let (a_digits, b_digits) = (whole(a_precision, a_scale), whole(b_precision, b_scale));
    let precision = result_digits(name, a_digits, b_digits);
    if precision > MAX_DECIMAL_PRECISION
        || !product_fits(a_type, a_precision, scale)
        || !product_fits(b_type, b_precision, scale)
    {
        return None;
    }
    let factor = format!("1{}", "0".repeat(usize::from(scale)));
    let scaled = |value: &Emitted| match value.data_type {
        PostgresType::Null => "CAST(NULL AS HUGEINT)".to_owned(),
        PostgresType::Numeric { scale: own, .. } => format!(
            "CAST(CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {own})) * {factor} AS HUGEINT)",
            value.sql
        ),
        _ => format!("(CAST({} AS HUGEINT) * {factor})", value.sql),
    };
    let data_type = PostgresType::Numeric {
        precision,
        scale,
        declared: false,
    };
    let whole_sql = format!("{name}({}, {})", scaled(left), scaled(right));
    let sql = match scale {
        0 => format!("CAST({whole_sql} AS {})", data_type.duckdb_name()),
        _ => format!(
            "CAST(CAST({whole_sql} AS DECIMAL({precision}, 0)) * 0.{}1 AS {})",
            "0".repeat(usize::from(scale) - 1),
            data_type.duckdb_name()
        ),
    };
    Some(typed(sql, data_type))
}

/// `div(a, b)`: both scaled to whole numbers at the larger scale, so DuckDB's integer `//` truncates the exact quotient toward zero and raises on a zero divisor, as PostgreSQL does.
pub(crate) fn div(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let resolved = |value: &Emitted, other: &Emitted| match value.data_type {
        PostgresType::Null => other.data_type,
        data_type => data_type,
    };
    let (a_type, b_type) = (resolved(left, right), resolved(right, left));
    let ((a_precision, a_scale), (b_precision, b_scale)) =
        (as_numeric(a_type)?, as_numeric(b_type)?);
    let scale = a_scale.max(b_scale);
    let precision = (a_precision - a_scale + scale).max(1);
    if precision > MAX_DECIMAL_PRECISION
        || !product_fits(a_type, a_precision, scale)
        || !product_fits(b_type, b_precision, scale)
    {
        return None;
    }
    let factor = format!("1{}", "0".repeat(usize::from(scale)));
    let folded = |value: &Emitted| match &value.literal {
        Some(Literal::Number(text)) => unscaled(&Decimal::parse(text)?, usize::from(scale)),
        _ => None,
    };
    let scaled = |value: &Emitted| match value.data_type {
        _ if let Some(whole) = folded(value) => whole.to_string(),
        PostgresType::Null => "CAST(NULL AS HUGEINT)".to_owned(),
        PostgresType::Numeric { scale: own, .. } if own > 0 => format!(
            "CAST(CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {own})) * {factor} AS HUGEINT)",
            value.sql
        ),
        _ if scale == 0 => format!("CAST({} AS HUGEINT)", value.sql),
        _ => format!("(CAST({} AS HUGEINT) * {factor})", value.sql),
    };
    let data_type = PostgresType::Numeric {
        precision,
        scale: 0,
        declared: false,
    };
    Some(typed(
        format!(
            "CAST(({} // {}) AS {})",
            scaled(left),
            scaled(right),
            data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// The digits a `gcd` has at most, those of the wider argument, or an `lcm`, those of both.
fn result_digits(name: &str, a_digits: u8, b_digits: u8) -> u8 {
    match name {
        "gcd" => a_digits.max(b_digits),
        _ => a_digits + b_digits,
    }
}

/// Whether an argument's product with the scaling factor fits, as DuckDB keeps a numeric's own scale on it.
fn product_fits(data_type: PostgresType, precision: u8, scale: u8) -> bool {
    !data_type.is_numeric() || precision + scale <= MAX_DECIMAL_PRECISION
}

/// A value's digits at `scale`, as a whole number.
fn unscaled(value: &Decimal, scale: usize) -> Option<i128> {
    let Ok(digits) = value.rounded(scale).digits.parse::<i128>() else {
        return None;
    };
    Some(if value.negative { -digits } else { digits })
}

/// `gcd` or `lcm` of two literal numbers, folded: smallints read as integer; `None` where PostgreSQL raises or the result needs over 38 digits.
fn folded_gcd_lcm(
    name: &str,
    (a, b): (&str, &str),
    integers: Option<PostgresType>,
) -> Option<Emitted> {
    let (a, b) = (Decimal::parse(a)?, Decimal::parse(b)?);
    let scale = a.scale.max(b.scale);
    let (x, y) = (unscaled(&a, scale)?, unscaled(&b, scale)?);
    let (mut p, mut q) = (x.checked_abs()?, y.checked_abs()?);
    while q != 0 {
        (p, q) = (q, p % q);
    }
    let value = match (name, p) {
        ("gcd", _) => p,
        (_, 0) => 0,
        _ => (x / p).checked_mul(y)?.checked_abs()?,
    };
    match integers {
        Some(PostgresType::SmallInt) => integer(value, PostgresType::Integer),
        Some(wider) => integer(value, wider),
        None => {
            let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
            let Ok(number) = typed_number(Decimal { scale, ..decimal }, false) else {
                return None;
            };
            Some(number)
        }
    }
}

/// `factorial(n)`: exact up to 33!, raising for a negative `n` and above 32177 as PostgreSQL does, and a guard between, where it returns more digits.
pub(crate) fn factorial(value: &Emitted) -> Option<Emitted> {
    if !(value.data_type.is_integral() || value.data_type == PostgresType::Null) {
        return None;
    }
    let data_type = PostgresType::Numeric {
        precision: MAX_DECIMAL_PRECISION,
        scale: 0,
        declared: false,
    };
    let name = data_type.duckdb_name();
    let raise = |message: &str| format!("CAST(error({}) AS {name})", quoted_text(message));
    let exact = |n: &str| format!("CAST(factorial(CAST({n} AS INTEGER)) AS {name})");
    let n = &value.sql;
    let sql = match &value.literal {
        Some(Literal::Number(text)) => match text.parse::<i64>() {
            Ok(below) if below < 0 => raise(NEGATIVE_FACTORIAL_ERROR),
            Ok(small) if small <= MAX_EXACT_FACTORIAL => {
                let Ok(last) = u128::try_from(small) else {
                    return None;
                };
                let value: u128 = (1..=last).product();
                let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
                return match typed_number(decimal, false) {
                    Ok(folded) => Some(Emitted {
                        data_type,
                        ..folded
                    }),
                    Err(_) => None,
                };
            }
            Ok(large) if large > MAX_FACTORIAL => raise(NUMERIC_OVERFLOW_ERROR),
            Ok(_) | Err(_) => return None,
        },
        _ => format!(
            "(CASE WHEN {n} < 0 THEN {} WHEN {n} <= {MAX_EXACT_FACTORIAL} THEN {} \
             WHEN {n} > {MAX_FACTORIAL} THEN {} WHEN {n} IS NOT NULL THEN {} END)",
            raise(NEGATIVE_FACTORIAL_ERROR),
            exact(n),
            raise(NUMERIC_OVERFLOW_ERROR),
            raise(UNREAD_FACTORIAL_ERROR),
        ),
    };
    Some(typed(sql, data_type))
}

/// `pg_size_pretty(bigint)`: PostgreSQL's walk over bytes, kB, MB, GB, TB and PB, a unit taken while the size stays within its limit, each later unit's size the bytes divided toward zero by its shift and rounded half away from zero. Folded for a literal.
pub(crate) fn size_pretty(value: &Emitted) -> Option<Emitted> {
    if !matches!(value.data_type, PostgresType::BigInt | PostgresType::Null) {
        return None;
    }
    let written = match &value.literal {
        Some(Literal::Number(text)) => Some(text.as_str()),
        _ => value
            .sql
            .strip_prefix("CAST(")
            .and_then(|rest| rest.strip_suffix(" AS BIGINT)")),
    };
    if let Some(Ok(bytes)) = written.map(str::parse::<i64>) {
        return Some(typed(quoted_text(&pretty_size(bytes)), PostgresType::Text));
    }
    let x = &value.sql;
    let sign = format!("CASE WHEN {x} < 0 THEN -1 ELSE 1 END");
    let mut arms = vec![format!(
        "WHEN {x} > -{BYTES_LIMIT} AND {x} < {BYTES_LIMIT} THEN CAST({x} AS VARCHAR) || ' bytes'"
    )];
    for (unit, shift) in SIZE_UNITS.iter().take(SIZE_UNITS.len() - 1) {
        let size = format!("({x} // {})", 1_i64 << shift);
        arms.push(format!(
            "WHEN {size} > -{ROUNDED_LIMIT} AND {size} < {ROUNDED_LIMIT} THEN CAST(({size} + {sign}) // 2 AS VARCHAR) || ' {unit}'"
        ));
    }
    let (unit, shift) = SIZE_UNITS[SIZE_UNITS.len() - 1];
    let size = format!("({x} // {})", 1_i64 << shift);
    Some(typed(
        format!(
            "CASE {} ELSE CAST(({size} + {sign}) // 2 AS VARCHAR) || ' {unit}' END",
            arms.join(" ")
        ),
        PostgresType::Text,
    ))
}

/// PostgreSQL's `pg_size_pretty` text of `bytes`.
fn pretty_size(bytes: i64) -> String {
    if bytes > -BYTES_LIMIT && bytes < BYTES_LIMIT {
        return format!("{bytes} bytes");
    }
    let rounded = |size: i64| (size + if size < 0 { -1 } else { 1 }) / 2;
    for (unit, shift) in SIZE_UNITS.iter().take(SIZE_UNITS.len() - 1) {
        let size = bytes / (1_i64 << shift);
        if size > -ROUNDED_LIMIT && size < ROUNDED_LIMIT {
            return format!("{} {unit}", rounded(size));
        }
    }
    let (unit, shift) = SIZE_UNITS[SIZE_UNITS.len() - 1];
    format!("{} {unit}", rounded(bytes / (1_i64 << shift)))
}
