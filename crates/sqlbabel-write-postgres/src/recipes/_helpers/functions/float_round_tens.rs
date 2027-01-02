//! `float_round_tens`: PostgreSQL's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Below 2 to the 53rd the text rounds as the exact number does. Above it two whole parts hold every digit, and from 1e25 on a number is its own answer.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN CAST(ROUND(CAST(CAST(# AS text) AS numeric), -{0}) AS float8) WHEN ABS(#) < 1e25 THEN CAST(ROUND(CAST(TRUNC(# / 1099511627776) AS numeric) * 1099511627776 + CAST(# - TRUNC(# / 1099511627776) * 1099511627776 AS numeric), -{0}) AS float8) ELSE # END"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 9007199254740992 THEN CAST(ROUND(CAST(CAST(# AS text) AS numeric), -{0}) AS float8) WHEN ABS(#) < 1e25 THEN CAST(ROUND(CAST(TRUNC(# / 1099511627776) AS numeric) * 1099511627776 + CAST(# - TRUNC(# / 1099511627776) * 1099511627776 AS numeric), -{0}) AS float8) ELSE # END"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN CAST(TRUNC(CAST(CAST(# AS text) AS numeric), -{0}) AS float8) WHEN ABS(#) < 1e25 THEN CAST(TRUNC(CAST(TRUNC(# / 1099511627776) AS numeric) * 1099511627776 + CAST(# - TRUNC(# / 1099511627776) * 1099511627776 AS numeric), -{0}) AS float8) ELSE # END"
        }
        (Rounding::HalfToEven, rule, ZeroSign::Dropped)
            if rule == DecimalsRule::ShortestText || rule == DecimalsRule::Exact && tens == 1 =>
        {
            "CAST(CASE WHEN ABS(CAST(CAST(# AS text) AS numeric) % 2e{0}) = {2} THEN TRUNC(CAST(CAST(# AS text) AS numeric), -{0}) ELSE ROUND(CAST(CAST(# AS text) AS numeric), -{0}) END AS float8)"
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
