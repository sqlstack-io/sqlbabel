//! `float_round_tens`: Databricks's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its own `ROUND` takes a text of the number, which rounds as the exact number does below 2 to the 53rd and to the nearest ten. Above it `%` is exact, and from 1e30 on a number is its own answer.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN ROUND(#, -{0}) WHEN ABS(#) < 1e30 AND ABS(# % {1}) >= {2} THEN # + (SIGN(#) * {1} - # % {1}) WHEN ABS(#) < 1e30 THEN # - # % {1} ELSE # END"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::AnyText, ZeroSign::Dropped) => "ROUND(#, -{0})",
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) if tens == 1 => {
            "ROUND(#, -{0})"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < {2} THEN # * 0 WHEN ABS(#) < 9007199254740992 THEN CAST(# / {1}D AS BIGINT) * {1}D WHEN ABS(#) < 1e30 THEN # - # % {1} ELSE # END"
        }
        (Rounding::HalfToEven, rule, ZeroSign::Dropped)
            if rule == DecimalsRule::AnyText || rule == DecimalsRule::Exact && tens == 1 =>
        {
            "BROUND(#, -{0})"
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
