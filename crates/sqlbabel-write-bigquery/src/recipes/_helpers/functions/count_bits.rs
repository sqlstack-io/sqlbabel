//! `count_bits`: BigQuery's SQL for how many bits of a whole number are 1.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{NumberType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The bits `BIT_COUNT` counts, whatever the type.
const COUNTED: u16 = 64;
/// What it gives.
const OWN: NumberType = NumberType::Whole(WholeType {
    bits: 64,
    signed: true,
});

/// `BIT_COUNT` makes every number a 64-bit one first. A number below zero has more 1 bits there, so those past the counted ones are cut off. An unsigned 64-bit number is a decimal here, and one past the largest signed number is first made the negative one with the same bits.
pub(crate) fn count_bits(value: WholeType, counted: u16, result: WholeType) -> Option<Vec<Piece>> {
    let pieces = match column_type(value)? {
        NumberType::Whole(_) if counted == COUNTED || (!value.signed && counted == value.bits) => {
            filled("BIT_COUNT(#)")
        }
        NumberType::Whole(_) if counted < COUNTED => vec![
            Piece::Sql("BIT_COUNT("),
            Piece::Operand(0),
            Piece::Sql(" & "),
            mask(counted)?,
            Piece::Sql(")"),
        ],
        NumberType::Decimal(_) if counted == COUNTED => filled(
            "BIT_COUNT(CAST(MOD(# + NUMERIC '9223372036854775808', NUMERIC '18446744073709551616') - NUMERIC '9223372036854775808' AS INT64))",
        ),
        NumberType::Whole(_) | NumberType::Decimal(_) => return None,
    };
    let wanted = column_type(result)?;
    if wanted == OWN {
        return Some(pieces);
    }
    cast(pieces, wanted)
}

/// The number whose lowest `counted` bits are 1. `None` past 127 bits.
fn mask(counted: u16) -> Option<Piece> {
    let next = 1_u128.checked_shl(counted.into())?;
    Some(Piece::Number(next.checked_sub(1)?))
}
