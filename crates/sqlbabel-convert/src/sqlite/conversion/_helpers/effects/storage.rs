//! How a table column stores a value: the affinity its declared type gives it, a literal folded by that affinity, and any other value checked against it.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::Column;
use crate::sqlite::conversion::_helpers::expressions::dispatch::{affinity, nullable};
use crate::sqlite::conversion::_helpers::queries::query::stored;
use crate::sqlite::conversion::_helpers::support::numbers::affinity_number;
use crate::sqlite::conversion::_helpers::support::tree::{outside, refused};
use crate::sqlite::conversion::_helpers::support::values::{
    literal_sql, reads_alike, real_text, single,
};
use crate::sqlite::conversion::constants::{DOUBLE_EXACT_INTEGER, INTEGER_REAL_LIMIT};
use crate::sqlite::conversion::models::{Emitted, Literal, StorageClass};

/// A value as a column stores it: its DuckDB SQL, and whether it may be NULL.
pub(crate) struct StoredValue {
    pub(crate) sql: String,
    pub(crate) nullable: bool,
}

/// The affinity SQLite's section 3.1 gives the declared type `data_type` of column `name`: INTEGER, REAL or TEXT; a column without a type, a BLOB or a NUMERIC one is refused, since its values keep classes a DuckDB column cannot hold.
pub(crate) fn column_affinity(data_type: &Value, name: &str) -> Result<StorageClass, Refusal> {
    if data_type.is_null() {
        return Err(refused(
            "column_def",
            format!("the column `{name}` has no type, so SQLite keeps each value's own class"),
        ));
    }
    match affinity(data_type)? {
        class @ (StorageClass::Integer | StorageClass::Real | StorageClass::Text) => Ok(class),
        _ => Err(refused(
            "column_def",
            format!(
                "the column `{name}` has BLOB or NUMERIC affinity, whose values keep classes a DuckDB column cannot hold"
            ),
        )),
    }
}

/// A real as an INTEGER column stores it, as `sqlite3VdbeIntegerAffinity` converts it: a whole value inside 64 bits.
fn whole(real: f64) -> Option<Literal> {
    (real == real.trunc() && real.abs() < INTEGER_REAL_LIMIT)
        .then_some(Literal::Integer(real as i64))
}

/// Text as a column of numeric affinity reads it, as `applyNumericAffinity` does: a number with only space around it, which both engines read alike.
fn number_of(text: &str) -> Option<Literal> {
    match reads_alike(text) {
        true => affinity_number(text),
        false => None,
    }
}

/// `value` as a column of `affinity` stores it, `None` where the affinity leaves it in another class: an INTEGER column reads text and whole reals as integers, a REAL column reads integers and text as reals, and a TEXT column writes numbers as SQLite's text.
pub(crate) fn stored_literal(value: &Literal, affinity: StorageClass) -> Option<Literal> {
    let exact = |integer: i64| integer.unsigned_abs() <= DOUBLE_EXACT_INTEGER;
    match (affinity, value) {
        (_, Literal::Text(text)) if text.contains('\0') => None,
        (StorageClass::Integer, Literal::Integer(_)) => Some(value.clone()),
        (StorageClass::Integer, Literal::Real(real)) => whole(*real),
        (StorageClass::Integer, Literal::Text(text)) => match number_of(text)? {
            Literal::Real(real) => whole(real),
            number => Some(number),
        },
        (StorageClass::Real, Literal::Integer(integer)) if exact(*integer) => {
            Some(Literal::Real(*integer as f64))
        }
        (StorageClass::Real, Literal::Real(real)) => Some(Literal::Real(real + 0.0)),
        (StorageClass::Real, Literal::Text(text)) => match number_of(text)? {
            Literal::Integer(integer) if exact(integer) => Some(Literal::Real(integer as f64)),
            Literal::Real(real) if real.is_finite() => Some(Literal::Real(real + 0.0)),
            _ => None,
        },
        (StorageClass::Text, Literal::Text(_)) => Some(value.clone()),
        (StorageClass::Text, Literal::Integer(integer)) => Some(Literal::Text(integer.to_string())),
        (StorageClass::Text, Literal::Real(real)) => real_text(*real).map(Literal::Text),
        _ => None,
    }
}

/// `value` as `column` stores it, written by the statement `kind`: a literal folded by the column's affinity, NULL, or an expression already of the column's class; refused where SQLite's affinity would change a value conversion does not know.
pub(crate) fn stored_value(
    value: &Emitted,
    column: &Column,
    kind: &str,
) -> Result<StoredValue, Refusal> {
    if let Some(literal) = single(value) {
        return match stored_literal(literal, column.affinity) {
            Some(folded) => Ok(StoredValue {
                sql: literal_sql(&folded),
                nullable: false,
            }),
            None => Err(outside(
                kind,
                format!(
                    "the column `{}` stores this value in a class conversion does not write",
                    column.name
                ),
            )),
        };
    }
    match value.class {
        StorageClass::Null => Ok(StoredValue {
            sql: "NULL".to_owned(),
            nullable: true,
        }),
        class if class == column.affinity => Ok(StoredValue {
            sql: stored(value),
            nullable: nullable(value),
        }),
        class => Err(outside(
            kind,
            format!(
                "the column `{}` applies {} affinity to a {} value, which no rule shows unchanged",
                column.name,
                column.affinity.name(),
                class.name()
            ),
        )),
    }
}
