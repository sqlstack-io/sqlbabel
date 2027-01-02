//! `whole_digits`: DuckDB's SQL for a whole number as text in another base.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The largest number `to_base` takes is the largest BIGINT.
const MOST: u16 = 64;

/// The largest base whose digits have no letters.
const MOST_WITHOUT_LETTERS: u8 = 10;
const BINARY: u8 = 2;
/// The bits of a HUGEINT.
const LONGEST: u16 = 128;

/// `hex` and `bin` make every number a 64-bit one first, or a 128-bit one where it is larger. `to_base` writes any base and fails below zero. The lowest number's digits are worked out from it, not written: DuckDB compares `a + 1` with a number without adding, so nothing else would notice a sum too large.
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
    column_type(value)?;
    let takes = value.bits < MOST || (value.signed && value.bits == MOST);
    let digits = match (base, below_zero) {
        (_, DigitsBelowZero::Null) if value.signed && takes => {
            based(filled("CASE WHEN # < 0 THEN NULL ELSE # END"), base)
        }
        (_, DigitsBelowZero::Null) if value.signed => return None,
        (_, DigitsBelowZero::Error) if value.signed && takes => based(filled("#"), base),
        (_, DigitsBelowZero::Error) if value.signed => return None,
        (2 | 16, DigitsBelowZero::MinusSign) if value.signed && takes => {
            let mut pieces = filled("CASE WHEN # < 0 THEN '-' ELSE '' END || ");
            pieces.extend(own(base, filled("abs(CAST(# AS HUGEINT))")));
            around("(", pieces, ")")
        }
        (8, DigitsBelowZero::MinusSign) if value.signed && takes => filled(
            "(CASE WHEN # < 0 THEN '-' ELSE '' END || CASE WHEN # < -9223372036854775807 THEN '1' || to_base(# & 9223372036854775807, 8, 21) ELSE to_base(abs(CAST(# AS BIGINT)), 8) END)",
        ),
        (_, DigitsBelowZero::MinusSign) if value.signed => return None,
        (2 | 16, DigitsBelowZero::Bits(bits)) if value.signed => own(base, held(value, bits)?),
        (8, DigitsBelowZero::Bits(MOST)) if value.signed && takes => filled(
            "CASE WHEN # < 0 THEN '1' || to_base(# & 9223372036854775807, 8, 21) ELSE to_base(#, 8) END",
        ),
        (_, DigitsBelowZero::Bits(bits)) if value.signed && takes && bits < MOST => {
            based(held(value, bits)?, base)
        }
        (_, DigitsBelowZero::Bits(_)) if value.signed => return None,
        (2 | 16, _) => own(base, filled("#")),
        _ if takes => based(filled("#"), base),
        _ => return None,
    };
    let digits = grouped(digits, whole_groups_of)?;
    Some(match letters {
        Letters::Capital => digits,
        Letters::Small if base <= MOST_WITHOUT_LETTERS => digits,
        Letters::Small => around("LOWER(", digits, ")"),
    })
}

fn own(base: u8, held: Vec<Piece>) -> Vec<Piece> {
    around(if base == BINARY { "bin(" } else { "hex(" }, held, ")")
}

fn based(held: Vec<Piece>, base: u8) -> Vec<Piece> {
    let mut pieces = around("to_base(", held, ", ");
    pieces.extend([Piece::Number(base.into()), Piece::Sql(")")]);
    pieces
}

/// The number with the wanted bits. `None` for more than there are.
fn held(value: WholeType, bits: u16) -> Option<Vec<Piece>> {
    let own = value.bits.max(MOST);
    if bits == own {
        return Some(filled("#"));
    }
    if bits > own {
        return (bits == LONGEST).then(|| filled("CAST(# AS HUGEINT)"));
    }
    Some(vec![Piece::Operand(0), Piece::Sql(" & "), mask(bits)?])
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
