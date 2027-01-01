//! `gcd_lcm`: DuckDB's SQL for the greatest common divisor and the lowest common multiple.

use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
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

/// Both answer in a BIGINT, or in a HUGEINT where a side does not fit one, and fail past it. A multiple can need the larger one for two sides that do not, so one of them is widened first. `None` for a UHUGEINT, which they do not take.
pub(crate) fn gcd_lcm(
    of: CommonOf,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let own = answer_type(left, right)?;
    let wide = match of {
        CommonOf::Divisor => own,
        CommonOf::Multiple => answer_type(own, result)?,
    };
    let mut pieces = vec![Piece::Sql(match of {
        CommonOf::Divisor => "gcd(",
        CommonOf::Multiple => "lcm(",
    })];
    let first = vec![Piece::Operand(0)];
    pieces.extend(if wide == own {
        first
    } else {
        cast(first, wide)?
    });
    pieces.extend([Piece::Sql(", "), Piece::Operand(1), Piece::Sql(")")]);
    if wide == result {
        return Some(pieces);
    }
    cast(pieces, result)
}

/// The smallest type they answer in that holds every value of both.
fn answer_type(left: WholeType, right: WholeType) -> Option<WholeType> {
    ANSWERS
        .into_iter()
        .find(|own| holds_whole(*own, left) && holds_whole(*own, right))
}
