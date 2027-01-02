//! `float_round_tens`: Snowflake's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Below 2 to the 53rd the quotient never rounds up to a half or a whole number that the exact one is below. Above it a NUMBER holds the number, and from 1e30 on it is its own answer.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN ROUND(# / {1}) * {1} WHEN ABS(#) < 1e30 THEN TO_DOUBLE(ROUND(CAST(# AS NUMBER(38, 0)), -{0})) ELSE # END"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 9007199254740992 THEN ROUND(# / {1}) * {1} WHEN ABS(#) < 1e30 THEN TO_DOUBLE(ROUND(CAST(# AS NUMBER(38, 0)), -{0})) ELSE # END"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN TRUNC(# / {1}) * {1} WHEN ABS(#) < 1e30 THEN TO_DOUBLE(TRUNC(CAST(# AS NUMBER(38, 0)), -{0})) ELSE # END"
        }
        (Rounding::HalfToEven, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 9007199254740992 THEN TO_DOUBLE(ROUND(CAST(# / {1} AS NUMBER(38, 20)), 0, 'HALF_TO_EVEN')) * {1} WHEN ABS(#) < 1e30 THEN TO_DOUBLE(ROUND(CAST(# AS NUMBER(38, 0)), -{0}, 'HALF_TO_EVEN')) ELSE # END"
        }
        _ => return None,
    };
    let power = 10_u128.pow(tens.into());
    let first = if rounding == Rounding::TowardZero {
        power
    } else {
        power / 2
    };
    filled_numbers(text, &[tens.into(), power, first])
}
