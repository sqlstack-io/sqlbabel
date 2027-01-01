//! `count_bits`: PostgreSQL's SQL for how many bits of a whole number are 1.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{NumberType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The bits of a BIGINT.
const LARGEST: u16 = 64;
/// The bits of an INTEGER.
const INTEGER: u16 = 32;
/// What `BIT_COUNT` gives.
const OWN: NumberType = NumberType::Whole(WholeType {
    bits: 64,
    signed: true,
});

/// `BIT_COUNT` takes bits only. INTEGER and BIGINT can be turned into them, and keep the lowest ones. An unsigned 64-bit number is a decimal here, and one past the largest signed number is first made the negative one with the same bits.
pub(crate) fn count_bits(value: WholeType, counted: u16, result: WholeType) -> Option<Vec<Piece>> {
    if counted > LARGEST {
        return None;
    }
    let mut pieces = filled(match column_type(value)? {
        NumberType::Whole(kind) if kind.bits == LARGEST => "BIT_COUNT(#::bit(",
        NumberType::Whole(_) if counted > INTEGER => "BIT_COUNT(CAST(# AS BIGINT)::bit(",
        NumberType::Whole(kind) if kind.bits == INTEGER => "BIT_COUNT(#::bit(",
        NumberType::Whole(_) => "BIT_COUNT(CAST(# AS INTEGER)::bit(",
        NumberType::Decimal(_) if value.bits == LARGEST => {
            "BIT_COUNT(CAST((# + 9223372036854775808) % 18446744073709551616 - 9223372036854775808 AS BIGINT)::bit("
        }
        NumberType::Decimal(_) => return None,
    });
    pieces.extend([Piece::Number(counted.into()), Piece::Sql("))")]);
    let wanted = column_type(result)?;
    if wanted == OWN {
        return Some(pieces);
    }
    cast(pieces, wanted)
}
