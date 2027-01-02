//! `whole_digits`: PostgreSQL's SQL for a whole number as text in another base.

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
/// The bits of an INTEGER.
const SHORT: u16 = 32;

/// `TO_HEX`, `TO_BIN` and `TO_OCT` write the bits of an INTEGER or a BIGINT, in small letters.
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
    let word = match base {
        2 => "TO_BIN(",
        8 => "TO_OCT(",
        16 => "TO_HEX(",
        _ => return None,
    };
    let digits = if below_zero == DigitsBelowZero::MinusSign && value.signed {
        let mut pieces = filled("CASE WHEN # < 0 THEN '-' ELSE '' END || ");
        pieces.push(Piece::Sql(word));
        pieces.extend(filled(size(value)?));
        pieces.push(Piece::Sql(")"));
        around("(", pieces, ")")
    } else {
        around(word, held(value, below_zero)?, ")")
    };
    let digits = grouped(digits, whole_groups_of)?;
    Some(match letters {
        Letters::Small => digits,
        Letters::Capital if base <= MOST_WITHOUT_LETTERS => digits,
        Letters::Capital => around("UPPER(", digits, ")"),
    })
}

/// A number without its sign. The lowest BIGINT has no such number, but its own bits are the digits wanted.
fn size(value: WholeType) -> Option<&'static str> {
    match column_type(value)? {
        NumberType::Whole(kind) if kind.bits == LONG => {
            Some("CASE WHEN # < -9223372036854775807 THEN # WHEN # < 0 THEN -# ELSE # END")
        }
        NumberType::Whole(_) => Some("ABS(CAST(# AS BIGINT))"),
        NumberType::Decimal(_) => None,
    }
}

/// The number with the wanted bits. An unsigned 64-bit number is a decimal here, and one past the largest signed number is first made the negative one with the same bits.
fn held(value: WholeType, below_zero: DigitsBelowZero) -> Option<Vec<Piece>> {
    let kind = match column_type(value)? {
        NumberType::Whole(kind) => kind,
        NumberType::Decimal(_) if value.bits == LONG && !value.signed => {
            return Some(filled(
                "CAST((# + 9223372036854775808) % 18446744073709551616 - 9223372036854775808 AS BIGINT)",
            ));
        }
        NumberType::Decimal(_) => return None,
    };
    match below_zero {
        DigitsBelowZero::Null if value.signed && kind.bits == LONG => {
            Some(filled("CASE WHEN # < 0 THEN NULL ELSE # END"))
        }
        DigitsBelowZero::Null if value.signed => Some(filled(
            "CASE WHEN # < 0 THEN NULL ELSE CAST(# AS BIGINT) END",
        )),
        DigitsBelowZero::Error if value.signed => Some(filled(
            "CASE WHEN # < 0 THEN CAST(SQRT(#) AS BIGINT) ELSE # END",
        )),
        DigitsBelowZero::Bits(bits) if value.signed && bits > LONG => None,
        DigitsBelowZero::Bits(SHORT) if value.signed && kind.bits == SHORT => Some(filled("#")),
        DigitsBelowZero::Bits(bits) if value.signed && bits < LONG => Some(vec![
            Piece::Sql("CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS BIGINT) & "),
            mask(bits)?,
        ]),
        _ if kind.bits == LONG => Some(filled("#")),
        _ => Some(filled("CAST(# AS BIGINT)")),
    }
}

/// Zeros in front of `digits` until they fill whole groups. Too many are put there, and the ones that are not needed are taken away.
fn grouped(digits: Vec<Piece>, whole_groups_of: u8) -> Option<Vec<Piece>> {
    match whole_groups_of {
        1 => Some(digits),
        2 => Some(around(
            "REGEXP_REPLACE('0' || ",
            digits,
            ", '^0*((..)+)$', '\\1')",
        )),
        8 => Some(around(
            "REGEXP_REPLACE('0000000' || ",
            digits,
            ", '^0*((........)+)$', '\\1')",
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
