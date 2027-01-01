//! `extreme`: DuckDB's SQL for the greatest or the least of two values.

use sqlbabel_tree::operations::main::sql::extreme_sql::extreme_sql;
use sqlbabel_tree::operations::models::{
    ExtremeFunctions, ExtremeOf, FloatWidth, Nulls, NumberType, Operation,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{cast, whole_to_decimal};
use crate::recipes::main::column_type::column_type;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;

/// `greatest` and `least` skip NULL, and always work out both sides. Between 0 and -0 the 32-bit ones do not always keep the first, so the 64-bit ones are used.
pub(crate) fn extreme(operation: Operation) -> Option<Vec<Piece>> {
    let pieces = extreme_sql(
        operation,
        ExtremeFunctions {
            greatest: "GREATEST(",
            least: "LEAST(",
            close: ")",
            nulls: Nulls::Skipped,
            stored,
            by_itself: |_, _, _| true,
            cast: in_type,
        },
    )?;
    if !matches!(
        operation,
        Operation::Extreme {
            value: ExtremeOf::Float {
                width: FloatWidth::Single,
                ..
            },
            ..
        }
    ) {
        return Some(pieces);
    }
    let mut single = vec![Piece::Sql("CAST(")];
    for piece in pieces {
        match piece {
            Piece::Operand(_) => {
                single.extend([Piece::Sql("CAST("), piece, Piece::Sql(" AS DOUBLE)")]);
            }
            other => single.push(other),
        }
    }
    single.push(Piece::Sql(" AS FLOAT)"));
    Some(single)
}

fn stored(kind: NumberType) -> Option<NumberType> {
    match kind {
        NumberType::Whole(whole) => column_type(whole),
        NumberType::Decimal(decimal) => (decimal.precision <= MAX_PRECISION).then_some(kind),
    }
}

/// DuckDB's own common type can round instead of failing, so a side it does not hold is always cast.
fn in_type(side: Vec<Piece>, _: NumberType, wanted: NumberType) -> Option<Vec<Piece>> {
    match wanted {
        NumberType::Whole(whole) => cast(side, whole),
        NumberType::Decimal(decimal) => Some(
            whole_to_decimal(decimal)
                .into_iter()
                .flat_map(|piece| match piece {
                    Piece::Operand(_) => side.clone(),
                    other => vec![other],
                })
                .collect(),
        ),
    }
}
