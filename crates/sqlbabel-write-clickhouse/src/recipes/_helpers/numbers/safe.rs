//! `safe`: ClickHouse's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::name;

/// The most bits a side has.
const MOST_BITS: u16 = 64;

/// The answer is worked out in 256 bits, which hold every one of two numbers of up to 64 bits, and the cast gives NULL for one that the wanted type does not hold.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    if left.bits.max(right.bits) > MOST_BITS {
        return None;
    }
    or_null(
        match operator {
            Operator::Add => "CAST(#, 'Nullable(Int256)') + @",
            Operator::Subtract => "CAST(#, 'Nullable(Int256)') - @",
            Operator::Multiply => "CAST(#, 'Nullable(Int256)') * @",
        },
        result,
    )
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value.bits > MOST_BITS {
        return None;
    }
    or_null("-CAST(#, 'Nullable(Int256)')", result)
}

fn or_null(exact: &'static str, result: WholeType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("accurateCastOrNull(")];
    pieces.extend(filled(exact));
    pieces.extend([
        Piece::Sql(", '"),
        Piece::Sql(name(result)?),
        Piece::Sql("')"),
    ]);
    Some(pieces)
}
