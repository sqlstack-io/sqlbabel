//! `count_bits`: ClickHouse's SQL for how many bits of a whole number are 1.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{accurate_cast, name};

/// The most bits a UInt8 can count.
const MOST_OF_A_BYTE: u16 = 128;

/// `bitCount` counts the bits of the number's own type, so a signed number is widened first when more are counted, and has the rest cut off when fewer are. It gives a UInt8, or a UInt16 for a 256-bit number.
pub(crate) fn count_bits(value: WholeType, counted: u16, result: WholeType) -> Option<Vec<Piece>> {
    let (pieces, bits) = if counted < value.bits {
        let cut = vec![
            Piece::Sql("bitCount(bitAnd("),
            Piece::Operand(0),
            Piece::Sql(", "),
            mask(counted)?,
            Piece::Sql("))"),
        ];
        (cut, value.bits)
    } else if counted == value.bits || !value.signed {
        (filled("bitCount(#)"), value.bits)
    } else {
        let wide = WholeType {
            bits: counted,
            signed: true,
        };
        let pieces = vec![
            Piece::Sql("bitCount(CAST("),
            Piece::Operand(0),
            Piece::Sql(", '"),
            Piece::Sql(name(wide)?),
            Piece::Sql("'))"),
        ];
        (pieces, counted)
    };
    let own = WholeType {
        bits: if bits > MOST_OF_A_BYTE { 16 } else { 8 },
        signed: false,
    };
    if own == result {
        return Some(pieces);
    }
    accurate_cast(pieces, result)
}

/// The number whose lowest `counted` bits are 1. `None` past 127 bits.
fn mask(counted: u16) -> Option<Piece> {
    let next = 1_u128.checked_shl(counted.into())?;
    Some(Piece::Number(next.checked_sub(1)?))
}
