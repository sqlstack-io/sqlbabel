//! `smallest_number`: the one number a divide by -1 has no room for, and the answers some warehouses give there.

use crate::operations::constants::LONGEST_PLAIN;
use crate::operations::models::{NumberType, OnZero, Operation, RemainderFails, WholeType};
use crate::writing::models::Piece;

/// The same operation without its answer for the smallest number over -1, the dividend's type, and that answer. `None` for an operation that has none, or whose quotient can be too large for another reason.
pub(crate) fn without_smallest(
    operation: Operation,
) -> Option<(Operation, WholeType, &'static str)> {
    let mut other = operation;
    match &mut other {
        Operation::WholeDivide {
            dividend: NumberType::Whole(dividend),
            divisor: NumberType::Whole(_),
            result: NumberType::Whole(result),
            on_zero: on_zero @ (OnZero::NullOrTooLarge | OnZero::ZeroOrTooLarge),
        } if dividend == result && dividend.signed => {
            let dividend = *dividend;
            let (plain, answer) = if *on_zero == OnZero::NullOrTooLarge {
                (OnZero::Null, "NULL")
            } else {
                (OnZero::Zero, "0")
            };
            *on_zero = plain;
            Some((other, dividend, answer))
        }
        Operation::Remainder {
            dividend: NumberType::Whole(dividend),
            fails: fails @ RemainderFails::NullOnSmallestOverMinusOne,
            ..
        } => {
            let dividend = *dividend;
            *fails = RemainderFails::Never;
            Some((other, dividend, "NULL"))
        }
        _ => None,
    }
}

/// The smallest number of a signed type. `None` past 128 bits.
pub(crate) fn smallest(kind: WholeType, long: (&'static str, &'static str)) -> Option<Vec<Piece>> {
    let size = 1_u128.checked_shl(u32::from(kind.bits).checked_sub(1)?)?;
    let (before, after) = if kind.bits > LONGEST_PLAIN {
        long
    } else {
        ("-", "")
    };
    Some(vec![
        Piece::Sql(before),
        Piece::Number(size),
        Piece::Sql(after),
    ])
}
