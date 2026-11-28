//! The number functions whose results DuckDB computes exactly as PostgreSQL does, its checks written out.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::postgres::conversion::_helpers::expressions::literals::{
    double_constant, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, float_arithmetic, float_literal,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::constants::{
    MAX_DECIMAL_PRECISION, NEGATIVE_ROOT_ERROR, RADIANS_PER_DEGREE,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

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
