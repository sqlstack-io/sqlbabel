//! `whole_digits`: ClickHouse's SQL for a whole number as text in another base.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{DigitsBelowZero, Letters, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::name;

/// The largest base whose digits have no letters.
const MOST_WITHOUT_LETTERS: u8 = 10;

/// `hex` and `bin` write every byte of the number's own type from the first that is not zero, so the zeros in front are taken away where they are not wanted.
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
    let (word, own_group) = match base {
        2 => ("bin(", 8),
        16 => ("hex(", 2),
        _ => return None,
    };
    let is_minus = below_zero == DigitsBelowZero::MinusSign && value.signed;
    let held = match below_zero {
        DigitsBelowZero::Bits(bits) if value.signed && bits > value.bits => {
            let wide = WholeType { bits, signed: true };
            vec![
                Piece::Sql("CAST("),
                Piece::Operand(0),
                Piece::Sql(", '"),
                Piece::Sql(name(wide)?),
                Piece::Sql("')"),
            ]
        }
        DigitsBelowZero::Bits(bits) if value.signed && bits < value.bits => vec![
            Piece::Sql("bitAnd("),
            Piece::Operand(0),
            Piece::Sql(", "),
            mask(bits)?,
            Piece::Sql(")"),
        ],
        DigitsBelowZero::Null if value.signed => filled("if(# < 0, NULL, #)"),
        DigitsBelowZero::Error if value.signed => {
            filled("if(throwIf(# < 0, 'number below zero'), NULL, #)")
        }
        DigitsBelowZero::MinusSign if value.signed => filled("abs(#)"),
        _ => filled("#"),
    };
    let digits = if whole_groups_of == own_group && !is_minus {
        around(word, held, ")")
    } else if whole_groups_of == 1 {
        let mut pieces = around("if(", held.clone(), " = 0, '0', trimLeft(");
        pieces.push(Piece::Sql(word));
        pieces.extend(held);
        pieces.push(Piece::Sql("), '0'))"));
        pieces
    } else {
        return None;
    };
    let digits = if is_minus {
        let mut pieces = filled("concat(if(# < 0, '-', ''), ");
        pieces.extend(digits);
        pieces.push(Piece::Sql(")"));
        pieces
    } else {
        digits
    };
    Some(match letters {
        Letters::Capital => digits,
        Letters::Small if base <= MOST_WITHOUT_LETTERS => digits,
        Letters::Small => around("lower(", digits, ")"),
    })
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
