//! `float_round_tens`: DuckDB's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Below 2 to the 53rd the quotient never rounds up to a half or a whole number that the exact one is below. Above it a HUGEINT holds the number, and one past that is its own answer.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN abs(#) < 9007199254740992 THEN round(# / {1}) * {1} ELSE coalesce(CAST(round(TRY_CAST(# AS HUGEINT), -{0}) AS DOUBLE), #) END"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "CASE WHEN abs(#) < 9007199254740992 THEN round(# / {1}) * {1} + 0 ELSE coalesce(CAST(round(TRY_CAST(# AS HUGEINT), -{0}) AS DOUBLE), #) END"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::ShortestText, ZeroSign::Dropped) => {
            "CASE WHEN abs(#) < 9007199254740992 THEN round(# / {1}) * {1} + 0 ELSE coalesce(CAST(round(TRY_CAST(CAST(# AS VARCHAR) AS DECIMAL(38, 0)), -{0}) AS DOUBLE), #) END"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "CASE WHEN abs(#) < 9007199254740992 THEN trunc(# / {1}) * {1} ELSE coalesce(CAST(TRY_CAST(# AS HUGEINT) // {1} * {1} AS DOUBLE), #) END"
        }
        (Rounding::HalfToEven, rule, ZeroSign::Dropped)
            if rule == DecimalsRule::ShortestText || rule == DecimalsRule::Exact && tens == 1 =>
        {
            "CASE WHEN abs(#) < 9007199254740992 THEN round_even(# / {1}, 0) * {1} + 0 ELSE coalesce(CAST(round_even(TRY_CAST(CAST(# AS VARCHAR) AS DECIMAL(38, 0)), -{0}) AS DOUBLE), #) END"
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
