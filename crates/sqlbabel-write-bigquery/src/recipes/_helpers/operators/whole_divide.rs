//! `whole_divide`: BigQuery's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{NumberType, Operation, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::_helpers::operators::exact_divide::{fits_bignumeric, fits_numeric};
use crate::recipes::main::column_type::column_type;

/// The SQL for either operation. `None` for any other.
pub(crate) fn cut(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            ..
        } => whole_divide(dividend, divisor, result),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            ..
        } => remainder(dividend, divisor, result, sign),
        _ => None,
    }
}

/// `DIV` cuts exactly, and fails past the wider side's type, so the dividend is widened where the answer needs more.
fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
) -> Option<Vec<Piece>> {
    let (left_type, right_type, wanted) = (stored(dividend)?, stored(divisor)?, stored(result)?);
    let (left, right) = (exact_decimal(left_type)?, exact_decimal(right_type)?);
    let every = exact_quotient(left, right)?;
    let both_whole = matches!(
        (left_type, right_type),
        (NumberType::Whole(_), NumberType::Whole(_))
    );
    let widened = if both_whole {
        matches!(wanted, NumberType::Decimal(_)).then_some(wanted)
    } else {
        let is_numeric = fits_numeric(left) && fits_numeric(right);
        (is_numeric && !fits_numeric(every)).then_some(NumberType::Decimal(every))
    };
    let mut pieces = vec![Piece::Sql("DIV(")];
    match widened {
        Some(kind) => pieces.extend(cast(vec![Piece::Operand(0)], kind)?),
        None => pieces.push(Piece::Operand(0)),
    }
    pieces.extend([Piece::Sql(", "), Piece::Operand(1), Piece::Sql(")")]);
    if both_whole && left_type == wanted {
        return Some(pieces);
    }
    cast(pieces, wanted)
}

/// `MOD` has the dividend's sign.
fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let (left_type, right_type, wanted) = (stored(dividend)?, stored(divisor)?, stored(result)?);
    let own = vec![
        Piece::Sql("MOD("),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(")"),
    ];
    let answer = signed_remainder(sign, own, vec![Piece::Operand(1)])?;
    let both_whole = matches!(
        (left_type, right_type),
        (NumberType::Whole(_), NumberType::Whole(_))
    );
    if both_whole && left_type == wanted {
        return Some(answer);
    }
    cast(answer, wanted)
}

fn stored(kind: NumberType) -> Option<NumberType> {
    match kind {
        NumberType::Whole(whole) => column_type(whole),
        NumberType::Decimal(decimal) => fits_bignumeric(decimal).then_some(kind),
    }
}
