//! `whole_divide`: ClickHouse's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, RemainderSign};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::whole::accurate_cast;

/// The most digits a ClickHouse decimal holds.
const MAX_PRECISION: u8 = 76;
/// The bits both whole numbers are widened to.
const WIDEST: u16 = 256;

/// `intDiv` on two sides of one type wide enough that nothing wraps.
pub(crate) fn whole_divide(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    null_over_zero_fails: bool,
) -> Option<Vec<Piece>> {
    let (left, right) = widened(dividend, divisor, null_over_zero_fails)?;
    let mut pieces = vec![Piece::Sql("intDiv(")];
    pieces.extend(left);
    pieces.push(Piece::Sql(", "));
    pieces.extend(right);
    pieces.push(Piece::Sql(")"));
    in_type(pieces, result, true)
}

/// `%` on two sides of one type, where it has the dividend's sign.
pub(crate) fn remainder(
    dividend: NumberType,
    divisor: NumberType,
    result: NumberType,
    sign: RemainderSign,
    null_over_zero_fails: bool,
) -> Option<Vec<Piece>> {
    let (mut own, right) = widened(dividend, divisor, null_over_zero_fails)?;
    own.push(Piece::Sql(" % "));
    own.extend(right);
    let is_whole = matches!(
        (dividend, divisor),
        (NumberType::Whole(_), NumberType::Whole(_))
    );
    let (_, plain) = widened(dividend, divisor, true)?;
    in_type(signed_remainder(sign, own, plain), result, is_whole)
}

/// Both sides in 256 bits, or with 76 digits and the same decimals. ClickHouse's own answer depends on their types, and between different ones it can be wrong without an error. It also fails when NULL is divided by zero, so the divisor becomes NULL there unless that is wanted. `None` when the sides do not fit.
fn widened(
    dividend: NumberType,
    divisor: NumberType,
    null_over_zero_fails: bool,
) -> Option<(Vec<Piece>, Vec<Piece>)> {
    let (left, right) =
        if let (NumberType::Whole(left), NumberType::Whole(right)) = (dividend, divisor) {
            if left.bits >= WIDEST || right.bits >= WIDEST {
                return None;
            }
            let wide = |position| {
                vec![
                    Piece::Sql("toInt256("),
                    Piece::Operand(position),
                    Piece::Sql(")"),
                ]
            };
            (wide(0), wide(1))
        } else {
            let (left, right) = (exact_decimal(dividend)?, exact_decimal(divisor)?);
            let whole = |side: DecimalType| side.precision.checked_sub(side.scale);
            let scale = left.scale.max(right.scale);
            let digits = whole(left)?
                .max(whole(right)?)
                .checked_add(scale)?
                .checked_add(scale)?;
            if digits > MAX_PRECISION {
                return None;
            }
            let kind = DecimalType {
                precision: MAX_PRECISION,
                scale,
            };
            (
                decimal(vec![Piece::Operand(0)], kind),
                decimal(vec![Piece::Operand(1)], kind),
            )
        };
    if null_over_zero_fails {
        return Some((left, right));
    }
    let mut guarded = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" IS NULL THEN NULL ELSE "),
    ];
    guarded.extend(right);
    guarded.push(Piece::Sql(" END"));
    Some((left, guarded))
}

/// `value` in the wanted type, or an error when it does not fit. ClickHouse has no cast from 256 bits to a decimal, but converts such a number itself beside one, here zero.
fn in_type(value: Vec<Piece>, kind: NumberType, is_whole: bool) -> Option<Vec<Piece>> {
    match kind {
        NumberType::Whole(whole) => accurate_cast(value, whole),
        NumberType::Decimal(wanted) if is_whole => {
            let mut pieces = value;
            pieces.push(Piece::Sql(" + "));
            pieces.extend(decimal(vec![Piece::Number(0)], wanted));
            Some(pieces)
        }
        NumberType::Decimal(wanted) => Some(decimal(value, wanted)),
    }
}

fn decimal(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(", 'Nullable(Decimal("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))')"),
    ]);
    pieces
}
