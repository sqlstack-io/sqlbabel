//! `common`: DuckDB's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::holds_whole::holds_whole;
use sqlbabel_tree::operations::models::{CommonOf, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;

/// The types they answer in, the smaller one first.
const ANSWERS: [WholeType; 2] = [
    WholeType {
        bits: 64,
        signed: true,
    },
    WholeType {
        bits: 128,
        signed: true,
    },
];

/// Both answer in a BIGINT, or in a HUGEINT where a side does not fit one, and fail past it. `None` for a UHUGEINT, which they do not take, and for an answer in a type larger than theirs.
pub(crate) fn common(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let own = ANSWERS
        .into_iter()
        .find(|kind| holds_whole(*kind, left) && holds_whole(*kind, right))?;
    let plain = filled(match of {
        CommonOf::Divisor => "gcd(#, @)",
        CommonOf::Multiple => "lcm(#, @)",
    });
    if own == result {
        return Some(plain);
    }
    if result.bits > own.bits {
        return None;
    }
    cast(plain, result)
}
