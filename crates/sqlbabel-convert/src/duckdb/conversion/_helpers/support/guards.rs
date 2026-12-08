//! Guards: a value checked against bounds where BigQuery's wider type would keep what DuckDB rejects,
//! operands read as FLOAT64, and the divergences of BigQuery raising where DuckDB returns a value.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{
    FLOAT_RAISE_DIVERGENCE, INT64_RAISE_DIVERGENCE, INTEGER_OVERFLOW_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The most digits a DECIMAL may have for its values to read as FLOAT64 alike on both engines: below
/// 2^53 its unscaled value is exact as a double, so DuckDB's one division by a power of ten rounds once.
const EXACT_DOUBLE_DIGITS: u8 = 15;

/// What a guard gives for a value outside its bounds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Outside<'a> {
    /// Raise with this message.
    Raise(&'a str),
    /// Return NULL, as `TRY_CAST` does.
    Null,
}

/// `sql` of the integer type `data_type`, raising as DuckDB raises when the value leaves the type.
/// BigQuery computes in INT64, which raises itself beyond it, so only narrower bounds are written.
pub(crate) fn ranged(sql: String, data_type: DuckdbType, what: &str, site: Site<'_>) -> Emitted {
    let (low, high) = data_type.integer_range().unwrap_or((i128::MIN, i128::MAX));
    // Negation and abs of a signed value can only leave its type upward.
    let low = match what.ends_with(" negation") || what.ends_with(" abs") {
        true if low < 0 => i128::MIN,
        _ => low,
    };
    let message = format!("{INTEGER_OVERFLOW_ERROR} in {what}");
    bounded(sql, data_type, (low, high), Outside::Raise(&message), site)
}

/// `sql` of `data_type`, its value kept within `low..=high` by the outcome `outside` gives.
pub(crate) fn bounded(
    sql: String,
    data_type: DuckdbType,
    (low, high): (i128, i128),
    outside: Outside<'_>,
    site: Site<'_>,
) -> Emitted {
    let (min, max) = (i128::from(i64::MIN), i128::from(i64::MAX));
    if high > max {
        site.log
            .divergence(INT64_RAISE_DIVERGENCE, &data_type.name());
    }
    // A bare column is read where it is tested; anything else is computed once and named `v`.
    let simple = sql
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '`'));
    let name = if simple { sql.as_str() } else { "v" };
    let test = match (low > min, high < max) {
        (true, true) => format!("{name} NOT BETWEEN {low} AND {high}"),
        (true, false) => format!("{name} < {low}"),
        (false, true) => format!("{name} > {high}"),
        (false, false) => {
            return Emitted {
                sql,
                data_type,
                constant: None,
                atomic: false,
                integer_literal: false,
            };
        }
    };
    let otherwise = match outside {
        Outside::Raise(message) => format!(
            "ERROR({})",
            crate::duckdb::conversion::_helpers::support::text::string_literal(message)
        ),
        Outside::Null => "NULL".to_owned(),
    };
    let sql = match simple {
        true => format!("IF({test}, {otherwise}, {sql})"),
        false => format!("WITH(v AS {sql}, IF({test}, {otherwise}, v))"),
    };
    Emitted {
        sql,
        data_type,
        constant: None,
        atomic: true,
        integer_literal: false,
    }
}

/// The operand as a DOUBLE, converted as DuckDB converts it; refused where BigQuery could round it otherwise.
pub(crate) fn doubled(kind: &str, operand: &Emitted) -> Result<Emitted, Refusal> {
    let as_double = |sql: String| Emitted {
        sql: format!("CAST({sql} AS FLOAT64)"),
        data_type: DuckdbType::Double,
        constant: None,
        atomic: true,
        integer_literal: false,
    };
    match (operand.data_type, &operand.constant) {
        (DuckdbType::Double, _) => Ok(operand.clone()),
        (_, Some(Constant::Null)) => Ok(constant(Constant::Null, DuckdbType::Double)),
        (_, Some(Constant::Int(value))) => Ok(constant(
            Constant::Double(*value as f64),
            DuckdbType::Double,
        )),
        (DuckdbType::Decimal { scale, .. }, Some(Constant::Decimal(unscaled))) => Ok(constant(
            Constant::Double(*unscaled as f64 / 10f64.powi(i32::from(scale))),
            DuckdbType::Double,
        )),
        (data_type, _) if data_type.is_integer() => Ok(as_double(operand.sql.clone())),
        (DuckdbType::Decimal { precision, .. }, _) if precision <= EXACT_DOUBLE_DIGITS => {
            Ok(as_double(operand.sql.clone()))
        }
        (data_type, _) => Err(outside(
            kind,
            format!(
                "DuckDB reads a {} as a DOUBLE in a way no rule shows BigQuery rounds alike",
                data_type.name()
            ),
        )),
    }
}

/// The largest result magnitude a value known at convert time may reach for both engines to agree it is finite without checking it.
const SAFE_MAGNITUDE: f64 = 1e300;

/// Records that BigQuery raises on a FLOAT64 overflow or an argument outside the function's domain, where DuckDB returns an infinity or NaN.
pub(crate) fn float_raise(site: Site<'_>, construct: &str) {
    site.log.divergence(FLOAT_RAISE_DIVERGENCE, construct);
}

/// As [`float_raise`], unless the operands are known and `result`, computed from them at convert time, is plainly finite: then neither engine raises.
pub(crate) fn float_raise_unless_known(site: Site<'_>, construct: &str, result: Option<f64>) {
    match result {
        Some(value) if value.abs() < SAFE_MAGNITUDE => {}
        _ => float_raise(site, construct),
    }
}

/// A known DOUBLE operand's value; `None` for any other.
pub(crate) fn known_double(operand: &Emitted) -> Option<f64> {
    match operand.constant {
        Some(Constant::Double(value)) if value.is_finite() => Some(value),
        _ => None,
    }
}
