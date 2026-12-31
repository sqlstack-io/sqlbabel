//! `whole_digits`: Snowflake's SQL for a whole number as text in another base.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The most bits `TO_CHAR` writes with these letters.
const MOST: u16 = 64;

/// Each hex digit as four binary ones, without the zeros in front. 0 and 1 go first, so no digit already written is replaced.
const TO_BITS: (&str, &str) = (
    "REGEXP_REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(",
    ", '0', '0000'), '1', '0001'), '2', '0010'), '3', '0011'), '4', '0100'), '5', '0101'), '6', '0110'), '7', '0111'), '8', '1000'), '9', '1001'), 'A', '1010'), 'B', '1011'), 'C', '1100'), 'D', '1101'), 'E', '1110'), 'F', '1111'), '^0+(.)', '\\\\1')",
);

/// The largest base whose digits have no letters.
const MOST_WITHOUT_LETTERS: u8 = 10;

/// `TO_CHAR` writes 64 bits in base 16. Base 2 has no function, so each of those digits becomes four.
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
    let hex = match below_zero {
        DigitsBelowZero::Bits(bits) if value.signed && value.bits > bits && bits <= MOST => {
            let limit = 1_u128.checked_shl(bits.checked_sub(1)?.into())?;
            vec![
                Piece::Sql("TO_CHAR(CASE WHEN "),
                Piece::Operand(0),
                Piece::Sql(" < -"),
                Piece::Number(limit),
                Piece::Sql(" OR "),
                Piece::Operand(0),
                Piece::Sql(" >= "),
                Piece::Number(limit),
                Piece::Sql(" THEN CAST('number out of range' AS NUMBER(38, 0)) WHEN "),
                Piece::Operand(0),
                Piece::Sql(" < 0 THEN "),
                Piece::Operand(0),
                Piece::Sql(" + "),
                Piece::Number(limit.checked_mul(2)?),
                Piece::Sql(" ELSE "),
                Piece::Operand(0),
                Piece::Sql(" END, 'FMXXXXXXXXXXXXXXXX')"),
            ]
        }
        _ if column_type(value).is_none() => return None,
        DigitsBelowZero::Bits(bits) if value.signed && bits < MOST => {
            let step = 1_u128.checked_shl(bits.into())?;
            vec![
                Piece::Sql("TO_CHAR(IFF("),
                Piece::Operand(0),
                Piece::Sql(" < 0, "),
                Piece::Operand(0),
                Piece::Sql(" + "),
                Piece::Number(step),
                Piece::Sql(", "),
                Piece::Operand(0),
                Piece::Sql("), 'FMXXXXXXXXXXXXXXXX')"),
            ]
        }
        DigitsBelowZero::Bits(bits) if value.signed && bits > MOST => return None,
        DigitsBelowZero::MinusSign if value.signed => {
            filled("TO_CHAR(ABS(#), 'FMXXXXXXXXXXXXXXXX')")
        }
        DigitsBelowZero::Error if value.signed => filled(
            "TO_CHAR(IFF(# < 0, CAST('number below zero' AS NUMBER(38, 0)), #), 'FMXXXXXXXXXXXXXXXX')",
        ),
        _ => filled("TO_CHAR(#, 'FMXXXXXXXXXXXXXXXX')"),
    };
    let size = match base {
        2 => around(TO_BITS.0, hex, TO_BITS.1),
        16 => hex,
        _ => return None,
    };
    let digits = if below_zero == DigitsBelowZero::MinusSign && value.signed {
        let mut pieces = filled("CONCAT(IFF(# < 0, '-', ''), ");
        pieces.extend(size);
        pieces.push(Piece::Sql(")"));
        pieces
    } else {
        size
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
            "), '^0*((..)+)$', '\\\\1')",
        )),
        8 => Some(around(
            "REGEXP_REPLACE(CONCAT('0000000', ",
            digits,
            "), '^0*((........)+)$', '\\\\1')",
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
