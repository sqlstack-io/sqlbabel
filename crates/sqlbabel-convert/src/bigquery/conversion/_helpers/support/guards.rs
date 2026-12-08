//! Guards: the checks BigQuery makes that DuckDB does not, each folded when conversion knows its operands.

use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The conditions that together raise one error: `None` when a known operand rules the error out, empty when known operands raise it on every row.
pub(crate) type Conditions = Option<Vec<String>>;

/// One part of a check on `value`: dropped when the value is known to pass `holds`, the whole check ruled out when it is known to fail, `sql` otherwise.
pub(crate) fn part(
    value: &Emitted,
    holds: impl Fn(&Constant) -> bool,
    sql: String,
) -> Option<String> {
    match &value.constant {
        Some(Constant::Null) => None,
        Some(constant) if holds(constant) => Some(String::new()),
        Some(_) => None,
        None => Some(sql),
    }
}

/// The parts of one check, `None` when any rules it out.
pub(crate) fn conditions(parts: Vec<Option<String>>) -> Conditions {
    let parts: Vec<String> = parts.into_iter().collect::<Option<Vec<String>>>()?;
    Some(parts.into_iter().filter(|part| !part.is_empty()).collect())
}

/// `result` behind `checks`: each raises its message, or with `safe` gives NULL, when its conditions hold.
pub(crate) fn guarded(
    checks: Vec<(Conditions, &str)>,
    result: String,
    data_type: BigqueryType,
    safe: bool,
) -> Emitted {
    let outcome = |message: &str| match safe {
        true => "NULL".to_owned(),
        false => format!("error({})", quoted_text(message)),
    };
    let mut whens: Vec<String> = Vec::new();
    for (conditions, message) in checks {
        let Some(conditions) = conditions else {
            continue;
        };
        if conditions.is_empty() {
            let sql = match safe {
                true => format!("CAST(NULL AS {})", data_type.duckdb_name()),
                false => format!("CAST({} AS {})", outcome(message), data_type.duckdb_name()),
            };
            return typed(sql, data_type);
        }
        whens.push(format!(
            "WHEN {} THEN {}",
            conditions.join(" AND "),
            outcome(message)
        ));
    }
    match whens.is_empty() {
        true => typed(result, data_type),
        false => typed(
            format!("(CASE {} ELSE {result} END)", whens.join(" ")),
            data_type,
        ),
    }
}

/// An expression of a known type whose value conversion does not know.
pub(crate) fn typed(sql: String, data_type: BigqueryType) -> Emitted {
    Emitted {
        sql,
        data_type,
        constant: None,
    }
}

/// `value` as a DuckDB string literal.
pub(crate) fn quoted_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// The value as a double, `None` unless it is a known number.
pub(crate) fn float_value(constant: &Constant) -> Option<f64> {
    match constant {
        Constant::Int(value) => Some(*value as f64),
        Constant::Float(value) => Some(*value),
        Constant::Numeric(text) => {
            let Ok(value) = text.parse::<f64>() else {
                return None;
            };
            Some(value)
        }
        _ => None,
    }
}

/// Whether the value is a known number that `holds`.
pub(crate) fn number_holds(constant: &Constant, holds: impl Fn(f64) -> bool) -> bool {
    float_value(constant).is_some_and(holds)
}

/// Whether the value may be infinite or NaN: a FLOAT64 conversion does not know to be finite.
pub(crate) fn may_be_nonfinite(value: &Emitted) -> bool {
    value.data_type == BigqueryType::Float64
        && !value
            .constant
            .as_ref()
            .is_some_and(|constant| number_holds(constant, f64::is_finite))
}

/// The check part that `value` is finite: dropped for an INT64, a NUMERIC or a known finite FLOAT64.
pub(crate) fn finite_part(value: &Emitted) -> Option<String> {
    match may_be_nonfinite(value) {
        true => part(
            value,
            |constant| number_holds(constant, f64::is_finite),
            format!("isfinite({})", value.sql),
        ),
        false => Some(String::new()),
    }
}
