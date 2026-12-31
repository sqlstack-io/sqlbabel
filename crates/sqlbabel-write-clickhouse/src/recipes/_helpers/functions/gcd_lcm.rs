//! `gcd_lcm`: ClickHouse's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{CommonFails, CommonOf, Operation, PastType, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::accurate_cast;

/// ClickHouse's own answers grow no further than this many bits.
const LARGEST_GROWN: u16 = 64;
/// The most bits of a side that the widened SQL holds with room to spare.
const MOST_BITS: u16 = 128;

/// ClickHouse's own functions fail on zero and on the limits of the types, and `lcm` wraps round past 64 bits or more. They are used alone only where that is what is wanted. Otherwise both sides are widened to 256 bits, whose limits they never reach, and `nullIf` keeps zero away: `coalesce` then gives the other side, or zero. `None` for any other operation.
pub(crate) fn gcd_lcm(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Common {
        of,
        left,
        right,
        result,
        past,
        fails,
    } = operation
    else {
        return None;
    };
    match fails {
        CommonFails::ZeroAndLimits => (own_type(left, right) == result).then(|| {
            filled(match of {
                CommonOf::Divisor => "gcd(#, @)",
                CommonOf::Multiple => "lcm(#, @)",
            })
        }),
        CommonFails::Never if past == PastType::Wraps || left.bits.max(right.bits) > MOST_BITS => {
            None
        }
        CommonFails::Never => accurate_cast(
            filled(match of {
                CommonOf::Divisor => {
                    "coalesce(gcd(nullIf(CAST(#, 'Nullable(Int256)'), 0), nullIf(CAST(@, 'Nullable(Int256)'), 0)), abs(CAST(#, 'Nullable(Int256)')) + abs(CAST(@, 'Nullable(Int256)')))"
                }
                CommonOf::Multiple => {
                    "coalesce(lcm(nullIf(CAST(#, 'Nullable(Int256)'), 0), nullIf(CAST(@, 'Nullable(Int256)'), 0)), CAST(#, 'Nullable(Int256)') * CAST(@, 'Nullable(Int256)'))"
                }
            }),
            result,
        ),
    }
}

/// The type ClickHouse answers in: the next size up, to 64 bits, signed when either side is.
fn own_type(left: WholeType, right: WholeType) -> WholeType {
    let bits = left.bits.max(right.bits);
    WholeType {
        bits: if bits < LARGEST_GROWN {
            bits.saturating_mul(2)
        } else {
            bits
        },
        signed: left.signed || right.signed,
    }
}
