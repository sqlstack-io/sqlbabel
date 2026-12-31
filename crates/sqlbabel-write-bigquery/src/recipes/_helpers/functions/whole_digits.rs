//! `whole_digits`: BigQuery's SQL for a whole number as text in another base.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, NumberType, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// Each hex digit as four binary ones, without the zeros in front. 0 and 1 go first, so no digit already written is replaced.
const TO_BITS: (&str, &str) = (
    "REGEXP_REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(",
    ", '0', '0000'), '1', '0001'), '2', '0010'), '3', '0011'), '4', '0100'), '5', '0101'), '6', '0110'), '7', '0111'), '8', '1000'), '9', '1001'), 'A', '1010'), 'B', '1011'), 'C', '1100'), 'D', '1101'), 'E', '1110'), 'F', '1111'), '^0+(.)', r'\\1')",
);

/// The largest base whose digits have no letters.
const MOST_WITHOUT_LETTERS: u8 = 10;
/// The bits of a INT64.
const LONG: u16 = 64;

/// `FORMAT` writes bases 8 and 16 with a minus sign. The bits of a number below zero are written in parts, none of which is below zero. Base 2 has no function, so each digit of base 16 becomes four.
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
    let is_minus = below_zero == DigitsBelowZero::MinusSign && value.signed;
    let is_decimal = matches!(column_type(value)?, NumberType::Decimal(_));
    if is_decimal && (value.signed || value.bits != LONG) {
        return None;
    }
    let held = match below_zero {
        _ if is_decimal => filled(
            "CAST(MOD(# + NUMERIC '9223372036854775808', NUMERIC '18446744073709551616') - NUMERIC '9223372036854775808' AS INT64)",
        ),
        DigitsBelowZero::Error if value.signed => {
            filled("IF(# < 0, ERROR('number below zero'), #)")
        }
        DigitsBelowZero::Bits(bits) if value.signed && value.bits > bits && bits < LONG => {
            let limit = 1_u128.checked_shl(bits.checked_sub(1)?.into())?;
            vec![
                Piece::Sql("CASE WHEN "),
                Piece::Operand(0),
                Piece::Sql(" < -"),
                Piece::Number(limit),
                Piece::Sql(" OR "),
                Piece::Operand(0),
                Piece::Sql(" >= "),
                Piece::Number(limit),
                Piece::Sql(" THEN ERROR('number out of range') ELSE "),
                Piece::Operand(0),
                Piece::Sql(" & "),
                mask(bits)?,
                Piece::Sql(" END"),
            ]
        }
        DigitsBelowZero::Bits(bits) if value.signed && bits < LONG => {
            vec![Piece::Operand(0), Piece::Sql(" & "), mask(bits)?]
        }
        DigitsBelowZero::Bits(bits) if value.signed && bits > LONG => return None,
        _ => filled("#"),
    };
    let every_bit = is_decimal || (value.signed && below_zero == DigitsBelowZero::Bits(LONG));
    let digits = match (base, every_bit) {
        (8, false) => around("FORMAT('%o', ", held, ")"),
        (16, false) => around("FORMAT('%X', ", held, ")"),
        (2, false) if !is_minus => around(TO_BITS.0, around("FORMAT('%X', ", held, ")"), TO_BITS.1),
        (8, true) if !is_decimal => filled(
            "IF(# < 0, FORMAT('1%07o%07o%07o', # >> 42 & 0x1FFFFF, # >> 21 & 0x1FFFFF, # & 0x1FFFFF), FORMAT('%o', #))",
        ),
        (16, true) if !is_decimal => {
            filled("IF(# < 0, FORMAT('%X%08X', # >> 32, # & 0xFFFFFFFF), FORMAT('%X', #))")
        }
        (2, true) if !is_decimal => around(
            TO_BITS.0,
            filled("FORMAT('%X%08X', # >> 32, # & 0xFFFFFFFF)"),
            TO_BITS.1,
        ),
        _ => return None,
    };
    let digits = grouped(digits, whole_groups_of)?;
    Some(match letters {
        Letters::Capital => digits,
        Letters::Small if base <= MOST_WITHOUT_LETTERS => digits,
        Letters::Small => around("LOWER(", digits, ")"),
    })
}

/// Zeros in front of `digits` until they fill whole groups. Too many are put there, and the ones that are not needed are taken away.
fn grouped(digits: Vec<Piece>, whole_groups_of: u8) -> Option<Vec<Piece>> {
    match whole_groups_of {
        1 => Some(digits),
        2 => Some(around(
            "REGEXP_REPLACE(CONCAT('0', ",
            digits,
            "), '^0*((..)+)$', r'\\1')",
        )),
        8 => Some(around(
            "REGEXP_REPLACE(CONCAT('0000000', ",
            digits,
            "), '^0*((........)+)$', r'\\1')",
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
