//! `whole_divide`: PostgreSQL's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{NumberType, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// `/` between whole numbers cuts, and fails past the wider side's type. `div` cuts any two numbers and has no such limit.
pub(crate) fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
) -> Option<Vec<Piece>> {
    let wanted = stored(result)?;
    if wider(stored(dividend)?, stored(divisor)?) == Some(wanted) {
        return Some(vec![
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
        ]);
    }
    let pieces = vec![
        Piece::Sql("div("),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(")"),
    ];
    cast(pieces, wanted)
}

/// `%` has the dividend's sign.
pub(crate) fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let wanted = stored(result)?;
    let own = vec![Piece::Operand(0), Piece::Sql(" % "), Piece::Operand(1)];
    let answer = signed_remainder(sign, own, vec![Piece::Operand(1)])?;
    if wider(stored(dividend)?, stored(divisor)?) == Some(wanted) {
        return Some(answer);
    }
    cast(answer, wanted)
}

/// The type two whole numbers answer in. `None` when one is a decimal.
fn wider(dividend: NumberType, divisor: NumberType) -> Option<NumberType> {
    let (NumberType::Whole(left), NumberType::Whole(right)) = (dividend, divisor) else {
        return None;
    };
    Some(NumberType::Whole(if left.bits < right.bits {
        right
    } else {
        left
    }))
}

fn stored(kind: NumberType) -> Option<NumberType> {
    match kind {
        NumberType::Whole(whole) => column_type(whole),
        NumberType::Decimal(_) => Some(kind),
    }
}
