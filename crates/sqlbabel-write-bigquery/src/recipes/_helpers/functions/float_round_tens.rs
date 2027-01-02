//! `float_round_tens`: BigQuery's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its own functions round the exact number and keep a zero's sign.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => "ROUND(#, -{0})",
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "ROUND(#, -{0}) + 0"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => "TRUNC(#, -{0})",
        (Rounding::HalfToEven, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "IF(ABS(#) < 1e38, CAST(ROUND(CAST(# AS BIGNUMERIC) / {1}, 0, 'ROUND_HALF_EVEN') * {1} AS FLOAT64), #)"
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
