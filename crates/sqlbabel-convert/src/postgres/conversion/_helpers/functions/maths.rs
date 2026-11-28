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
    MAX_DECIMAL_PRECISION, MAX_EXACT_FACTORIAL, MAX_FACTORIAL, NEGATIVE_FACTORIAL_ERROR,
    NEGATIVE_ROOT_ERROR, NUMERIC_OVERFLOW_ERROR, RADIANS_PER_DEGREE, UNREAD_FACTORIAL_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The DOUBLE constant PostgreSQL's `RADIANS_PER_DEGREE` is.
fn radians_per_degree() -> Emitted {
    double_constant(RADIANS_PER_DEGREE.parse::<f64>().unwrap_or(0.0))
}

/// `degrees(x)`: `x / RADIANS_PER_DEGREE` in DOUBLE, raising on overflow as PostgreSQL's float division does.
pub(crate) fn degrees(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    float_arithmetic("/", (&x, &radians_per_degree()), PostgresType::Double, site).ok()
}

/// `radians(x)`: `x * RADIANS_PER_DEGREE` in DOUBLE, raising on underflow as PostgreSQL's float product does.
pub(crate) fn radians(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    float_arithmetic("*", (&x, &radians_per_degree()), PostgresType::Double, site).ok()
}

/// `sqrt(x)` and `|/ x` of a DOUBLE: correctly rounded in both engines, raising for a negative number.
pub(crate) fn sqrt(value: &Emitted) -> Option<Emitted> {
    let x = as_double(value)?;
    let error = format!(
        "CAST(error({}) AS DOUBLE)",
        quoted_text(&format!("{ARGUMENT_REJECTED}: {NEGATIVE_ROOT_ERROR}"))
    );
    let sql = match float_literal(&x) {
        Some(constant) if constant < 0.0 => error,
        Some(_) => format!("sqrt({})", x.sql),
        None => format!(
            "(CASE WHEN {x} < 0 THEN {error} ELSE sqrt({x}) END)",
            x = x.sql
        ),
    };
    Some(typed(sql, PostgresType::Double))
}

/// `ceil`, `floor`, `trunc` and one-argument `round`: DOUBLE in, DOUBLE out, `round` to even as C's `rint`; `numeric` in, scale 0 out.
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
            // Rounding a fraction can carry into a new digit, as 9.5 to 10.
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
fn as_double(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        PostgresType::Double => Some(value.clone()),
        PostgresType::Null => Some(typed(
            "CAST(NULL AS DOUBLE)".to_owned(),
            PostgresType::Double,
        )),
        _ => coerced(value, PostgresType::Double, "function")
            .ok()
            .map(|sql| typed(sql, PostgresType::Double)),
    }
}

/// `gcd(a, b)` and `lcm(a, b)`: on integers in the wider type, raising where the result leaves it;
/// on `numeric`, of the values scaled to whole numbers at the wider scale, scaled back.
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
        // gcd(smallint, smallint) has no one overload in PostgreSQL; smallint arguments read as integer otherwise.
        let wider = match wider {
            PostgresType::SmallInt if a_type == b_type => return None,
            PostgresType::SmallInt => PostgresType::Integer,
            other => other,
        };
        let (a, b) = (
            coerced(left, wider, name).ok()?,
            coerced(right, wider, name).ok()?,
        );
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
    // A gcd has at most the digits of the wider argument, an lcm at most those of both.
    let precision = match name {
        "gcd" => a_digits.max(b_digits),
        _ => a_digits + b_digits,
    };
    // DuckDB keeps a numeric's own scale on its product with the factor, so that product needs both.
    let product_fits = |data_type: PostgresType, precision: u8| {
        !data_type.is_numeric() || precision + scale <= MAX_DECIMAL_PRECISION
    };
    if precision > MAX_DECIMAL_PRECISION
        || !product_fits(a_type, a_precision)
        || !product_fits(b_type, b_precision)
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

/// `gcd` or `lcm` of two literal numbers, folded at convert time: on integers in the wider type, on
/// `numeric` at the wider scale; `None` where PostgreSQL raises or the result needs more than 38 digits.
fn folded_gcd_lcm(
    name: &str,
    (a, b): (&str, &str),
    integers: Option<PostgresType>,
) -> Option<Emitted> {
    let (a, b) = (Decimal::parse(a)?, Decimal::parse(b)?);
    let scale = a.scale.max(b.scale);
    // Each value's digits at the wider scale, as whole numbers.
    let unscaled = |value: &Decimal| -> Option<i128> {
        let digits = value.rounded(scale).digits.parse::<i128>().ok()?;
        Some(if value.negative { -digits } else { digits })
    };
    let (x, y) = (unscaled(&a)?, unscaled(&b)?);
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
        // smallint arguments read as integer, as PostgreSQL resolves gcd(smallint, integer).
        Some(PostgresType::SmallInt) => integer(value, PostgresType::Integer),
        Some(wider) => integer(value, wider),
        None => {
            let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
            typed_number(Decimal { scale, ..decimal }, false).ok()
        }
    }
}

/// `factorial(n)`: exact up to 33!, the largest a 38-digit decimal holds; raising for a negative `n`
/// and above 32177 as PostgreSQL does, and a guard between, where PostgreSQL returns more digits.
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
        Some(Literal::Number(text)) => match text.parse::<i64>().ok()? {
            below if below < 0 => raise(NEGATIVE_FACTORIAL_ERROR),
            small if small <= MAX_EXACT_FACTORIAL => {
                let value: u128 = (1..=u128::try_from(small).ok()?).product();
                let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
                return typed_number(decimal, false).ok().map(|folded| Emitted {
                    data_type,
                    ..folded
                });
            }
            large if large > MAX_FACTORIAL => raise(NUMERIC_OVERFLOW_ERROR),
            _ => return None,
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
