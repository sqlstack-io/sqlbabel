//! `whole_divide`: BigQuery's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{NumberType, OnZero, Operation, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::_helpers::operators::arithmetic::{BIGNUMERIC, NUMERIC};
use crate::recipes::_helpers::operators::exact_divide::{fits_bignumeric, fits_numeric};
use crate::recipes::main::column_type::column_type;

/// The SQL for either operation. `None` for any other.
pub(crate) fn cut(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        } => whole_divide(dividend, divisor, result, on_zero == OnZero::NullOrTooLarge),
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

/// `DIV` cuts exactly, and fails past the wider side's type, so the dividend is widened where the answer needs more. `SAFE.` makes that NULL, and is written only where the answer has its own type: a smaller whole number would be held in an INT64.
fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    is_safe: bool,
) -> Option<Vec<Piece>> {
    let (left_type, right_type, wanted) = (stored(dividend)?, stored(divisor)?, stored(result)?);
    let (left, right) = (exact_decimal(left_type)?, exact_decimal(right_type)?);
    let every = exact_quotient(left, right)?;
    let both_whole = matches!(
        (left_type, right_type),
        (NumberType::Whole(_), NumberType::Whole(_))
    );
    if is_safe {
        let own = if both_whole {
            left_type
        } else if fits_numeric(left) && fits_numeric(right) {
            NumberType::Decimal(NUMERIC)
        } else {
            NumberType::Decimal(BIGNUMERIC)
        };
        return (own == result).then(|| filled_sides("SAFE.DIV("));
    }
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

/// `name` around both sides.
fn filled_sides(name: &'static str) -> Vec<Piece> {
    vec![
        Piece::Sql(name),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(")"),
    ]
}

/// `MOD` has the dividend's sign.
fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
) -> Option<Vec<Piece>> {
    let (left_type, right_type, wanted) = (stored(dividend)?, stored(divisor)?, stored(result)?);
    let own = filled_sides("MOD(");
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
