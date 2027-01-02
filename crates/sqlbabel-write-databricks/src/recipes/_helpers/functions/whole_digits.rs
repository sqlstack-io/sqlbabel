//! `whole_digits`: Databricks's SQL for a whole number as text in another base.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    DigitsBelowZero, Letters, NumberType, Operation, WholeType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The largest base whose digits have no letters.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The bits of a BIGINT.
const LONG: u16 = 64;

/// `HEX` and `BIN` make every number a 64-bit one first. `CONV` of the number itself is wrong for the lowest one, so it starts from `HEX`.
pub(crate) fn whole_digits(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::WholeDigits {
        value,
        base,
        below_zero,
        letters,
        whole_groups_of,
    } = operation
    else {
        return None;
    };
    if value.signed && matches!(below_zero, DigitsBelowZero::Bits(bits) if value.bits > bits) {
        return None;
    }
    let digits = match below_zero {
        DigitsBelowZero::MinusSign if value.signed => {
            column_type(value)?;
            let mut pieces = filled("CONV(#, 10, -");
            pieces.extend([Piece::Number(base.into()), Piece::Sql(")")]);
            pieces
        }
        DigitsBelowZero::MinusSign
        | DigitsBelowZero::Bits(_)
        | DigitsBelowZero::Error
        | DigitsBelowZero::Null => from_bits(held(value, below_zero)?, base),
    };
    let digits = grouped(digits, whole_groups_of)?;
    Some(match letters {
        Letters::Capital => digits,
        Letters::Small if base <= MOST_WITHOUT_LETTERS => digits,
        Letters::Small => around("LOWER(", digits, ")"),
    })
}

/// The digits of a 64-bit number, whose bits are taken as they are.
fn from_bits(held: Vec<Piece>, base: u8) -> Vec<Piece> {
    match base {
        2 => around("BIN(", held, ")"),
        16 => around("HEX(", held, ")"),
        _ => {
            let mut pieces = around("CONV(HEX(", held, "), 16, ");
            pieces.extend([Piece::Number(base.into()), Piece::Sql(")")]);
            pieces
        }
    }
}

/// The 64-bit number with the wanted bits. An unsigned 64-bit number is a decimal here, and one past the largest signed number is first made the negative one with the same bits.
fn held(value: WholeType, below_zero: DigitsBelowZero) -> Option<Vec<Piece>> {
    match (column_type(value)?, below_zero) {
        (NumberType::Decimal(_), _) => Some(filled(
            "CAST((# + 9223372036854775808) % 18446744073709551616 - 9223372036854775808 AS BIGINT)",
        )),
        (NumberType::Whole(_), DigitsBelowZero::Null) if value.signed => {
            Some(filled("CASE WHEN # < 0 THEN NULL ELSE # END"))
        }
        (NumberType::Whole(_), DigitsBelowZero::Error) if value.signed => Some(filled(
            "CASE WHEN # < 0 THEN CAST(RAISE_ERROR('number below zero') AS BIGINT) ELSE # END",
        )),
        (NumberType::Whole(_), DigitsBelowZero::Bits(bits)) if value.signed && bits < LONG => {
            Some(vec![Piece::Operand(0), Piece::Sql(" & "), mask(bits)?])
        }
        (NumberType::Whole(_), DigitsBelowZero::Bits(bits)) if value.signed && bits > LONG => None,
        (NumberType::Whole(_), _) => Some(filled("#")),
    }
}

/// Zeros in front of `digits` until they fill whole groups. Too many are put there, and the ones that are not needed are taken away.
fn grouped(digits: Vec<Piece>, whole_groups_of: u8) -> Option<Vec<Piece>> {
    match whole_groups_of {
        1 => Some(digits),
        2 => Some(around(
            "REGEXP_REPLACE(CONCAT('0', ",
            digits,
            "), '^0*((..)+)$', '$1')",
        )),
        8 => Some(around(
            "REGEXP_REPLACE(CONCAT('0000000', ",
            digits,
            "), '^0*((........)+)$', '$1')",
        )),
        _ => None,
    }
}

/// `inner` between two pieces of SQL.
fn around(before: &'static str, inner: Vec<Piece>, after: &'static str) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(before)];
    pieces.extend(inner);
    pieces.push(Piece::Sql(after));
    pieces
}

/// The number whose lowest `counted` bits are 1. `None` past 127 bits.
fn mask(counted: u16) -> Option<Piece> {
    let next = 1_u128.checked_shl(counted.into())?;
    Some(Piece::Number(next.checked_sub(1)?))
}
