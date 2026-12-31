//! `count_bits`: DuckDB's SQL for how many bits of a whole number are 1.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;

/// The most bits of a number whose count a TINYINT holds, if it is signed.
const MOST_OF_A_TINYINT: u16 = 64;
/// The type `bit_count` does not take.
const UHUGEINT: WholeType = WholeType {
    bits: 128,
    signed: false,
};

/// `bit_count` counts the bits of the number's own type, so a signed number is widened first when more are counted, and has the rest cut off when fewer are. It gives a TINYINT, or a SMALLINT where that does not hold the answer.
pub(crate) fn count_bits(value: WholeType, counted: u16, result: WholeType) -> Option<Vec<Piece>> {
    if value == UHUGEINT {
        return None;
    }
    let (pieces, kind) = if counted < value.bits {
        let cut = vec![
            Piece::Sql("bit_count("),
            Piece::Operand(0),
            Piece::Sql(" & "),
            mask(counted)?,
            Piece::Sql(")"),
        ];
        (cut, value)
    } else if counted == value.bits || !value.signed {
        (filled("bit_count(#)"), value)
    } else {
        let wide = WholeType {
            bits: counted,
            signed: true,
        };
        let mut pieces = vec![Piece::Sql("bit_count(")];
        pieces.extend(cast(vec![Piece::Operand(0)], wide)?);
        pieces.push(Piece::Sql(")"));
        (pieces, wide)
    };
    if own_type(kind) == result {
        return Some(pieces);
    }
    cast(pieces, result)
}

/// The smallest signed type that holds as many as `kind` has bits.
fn own_type(kind: WholeType) -> WholeType {
    let holds = kind.bits < MOST_OF_A_TINYINT || (kind.signed && kind.bits == MOST_OF_A_TINYINT);
    WholeType {
        bits: if holds { 8 } else { 16 },
        signed: true,
    }
}

/// The number whose lowest `counted` bits are 1. `None` past 127 bits.
fn mask(counted: u16) -> Option<Piece> {
    let next = 1_u128.checked_shl(counted.into())?;
    Some(Piece::Number(next.checked_sub(1)?))
}
