//! `whole_divide`: ClickHouse's SQL for a divide cut to a whole number, and for what it leaves.

use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::signed_remainder::signed_remainder;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign, WholeType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::accurate_cast;

/// The most digits a ClickHouse decimal holds.
const MAX_PRECISION: u8 = 76;
/// ClickHouse's own answers grow no further than this many bits.
const LARGEST_GROWN: u16 = 64;
/// The bits both whole numbers are widened to.
const WIDEST: u16 = 256;

/// The SQL for either operation. `None` for any other.
pub(crate) fn cut(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        } => whole_divide([dividend, divisor], result, on_zero),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails: RemainderFails::Never,
        } => remainder([dividend, divisor], result, sign, on_zero),
        Operation::Remainder {
            dividend: NumberType::Whole(dividend),
            divisor: NumberType::Whole(divisor),
            result: NumberType::Whole(result),
            sign: RemainderSign::Dividend,
            on_zero,
            fails: RemainderFails::SmallestOverMinusOne,
        } => own_remainder([dividend, divisor], result, on_zero),
        _ => None,
    }
}

/// `intDiv` on two sides of one type wide enough that nothing wraps.
fn whole_divide(
    [dividend, divisor]: [NumberType; 2],
    result: NumberType,
    on_zero: OnZero,
) -> Option<Vec<Piece>> {
    let (left, right) = widened(dividend, divisor, on_zero != OnZero::Error)?;
    let mut pieces = vec![Piece::Sql("intDiv(")];
    pieces.extend(left);
    pieces.push(Piece::Sql(", "));
    pieces.extend(right);
    pieces.push(Piece::Sql(")"));
    let every = exact_quotient(exact_decimal(dividend)?, exact_decimal(divisor)?)?;
    in_type(pieces, result, Some(every.precision))
}

/// ClickHouse's own `%` of two signed numbers, which fails on the smallest one over -1. `None` unless it answers in `result`.
fn own_remainder(
    [dividend, divisor]: [WholeType; 2],
    result: WholeType,
    on_zero: OnZero,
) -> Option<Vec<Piece>> {
    let own = WholeType {
        bits: if divisor.bits < LARGEST_GROWN {
            divisor.bits.saturating_mul(2)
        } else {
            divisor.bits
        },
        signed: true,
    };
    (dividend.signed && divisor.signed && own == result).then(|| {
        filled(if on_zero == OnZero::Error {
            "# % CASE WHEN # IS NULL THEN NULL ELSE @ END"
        } else {
            "# % @"
        })
    })
}

/// `%` on two sides of one type, where it has the dividend's sign.
fn remainder(
    [dividend, divisor]: [NumberType; 2],
    result: NumberType,
    sign: RemainderSign,
    on_zero: OnZero,
) -> Option<Vec<Piece>> {
    let (mut own, right) = widened(dividend, divisor, on_zero != OnZero::Error)?;
    own.push(Piece::Sql(" % "));
    own.extend(right);
    let digits = match (dividend, divisor) {
        (NumberType::Whole(_), NumberType::Whole(_)) => Some(exact_decimal(divisor)?.precision),
        _ => None,
    };
    let (_, plain) = widened(dividend, divisor, true)?;
    in_type(signed_remainder(sign, own, plain)?, result, digits)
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

/// `value` in the wanted type, or an error when it does not fit. `digits` is the most a whole number has. ClickHouse has no cast from 256 bits to a decimal, but converts such a number itself beside one, here zero. With decimals that wraps round where it does not fit, so it is done in 76 digits first, which must hold every value.
fn in_type(value: Vec<Piece>, kind: NumberType, digits: Option<u8>) -> Option<Vec<Piece>> {
    match kind {
        NumberType::Whole(whole) => accurate_cast(value, whole),
        NumberType::Decimal(wanted) => {
            let Some(digits) = digits else {
                return Some(decimal(value, wanted));
            };
            if digits.checked_add(wanted.scale)? > MAX_PRECISION {
                return None;
            }
            let wide = DecimalType {
                precision: if wanted.scale == 0 {
                    wanted.precision
                } else {
                    MAX_PRECISION
                },
                scale: wanted.scale,
            };
            let mut pieces = value;
            pieces.push(Piece::Sql(" + "));
            pieces.extend(decimal(vec![Piece::Number(0)], wide));
            if wide == wanted {
                return Some(pieces);
            }
            Some(decimal(pieces, wanted))
        }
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
