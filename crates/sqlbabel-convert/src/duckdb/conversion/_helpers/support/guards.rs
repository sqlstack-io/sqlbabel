//! Guards: bounds BigQuery's wider types need, FLOAT64 operands, and BigQuery's raising divergences.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{
    FLOAT_RAISE_DIVERGENCE, INT64_RAISE_DIVERGENCE, INTEGER_OVERFLOW_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// The most digits a DECIMAL may have for both engines to read it as the same FLOAT64: DuckDB's DECIMAL of up to 18 digits and BigQuery's NUMERIC both round to the nearest double.
const EXACT_DOUBLE_DIGITS: u8 = 18;
/// The largest magnitude a value folded at convert time may reach for both engines to agree it is finite.
const SAFE_MAGNITUDE: f64 = 1e300;

/// What a guard gives for a value outside its bounds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Outside<'a> {
    /// Raise with this message.
    Raise(&'a str),
    /// Return NULL, as `TRY_CAST` does.
    Null,
}

/// The values a guard keeps, `low..=high`, and what it gives for any other.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds<'a> {
    pub(crate) low: i128,
    pub(crate) high: i128,
    pub(crate) outside: Outside<'a>,
}

/// `sql` of the integer type `data_type`, raising as DuckDB raises when the value leaves the type.
pub(crate) fn ranged(sql: String, data_type: DuckdbType, what: &str, site: Site<'_>) -> Emitted {
    let (low, high) = data_type.integer_range().unwrap_or((i128::MIN, i128::MAX));
    let low = match what.ends_with(" negation") || what.ends_with(" abs") {
        true if low < 0 => i128::MIN,
        _ => low,
    };
    let message = format!("{INTEGER_OVERFLOW_ERROR} in {what}");
    let bounds = Bounds {
        low,
        high,
        outside: Outside::Raise(&message),
    };
    bounded(sql, data_type, bounds, site)
}

/// `sql` of `data_type`, its value kept within the bounds; a bare column is tested where it is read.
pub(crate) fn bounded(
    sql: String,
    data_type: DuckdbType,
    bounds: Bounds<'_>,
    site: Site<'_>,
) -> Emitted {
    let Bounds { low, high, outside } = bounds;
    let (min, max) = (i128::from(i64::MIN), i128::from(i64::MAX));
    if high > max {
        site.log
            .divergence(INT64_RAISE_DIVERGENCE, &data_type.name());
    }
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
                json_read: None,
                list_null: ListNull::Unknown,
                fields: Vec::new(),
            };
        }
    };
    let otherwise = match outside {
        Outside::Raise(message) => format!("ERROR({})", string_literal(message)),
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
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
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
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
    };
    match (operand.data_type, &operand.constant) {
        (DuckdbType::Double, _) => Ok(operand.clone()),
        (_, Some(Constant::Null)) => Ok(constant(Constant::Null, DuckdbType::Double)),
        (_, Some(Constant::Int(value))) => Ok(constant(
            Constant::Double(*value as f64),
            DuckdbType::Double,
        )),
        (DuckdbType::Decimal { scale, .. }, Some(Constant::Decimal(unscaled))) => Ok(constant(
            Constant::Double(
                format!("{unscaled}e-{scale}")
                    .parse()
                    .unwrap_or(f64::NAN),
            ),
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
