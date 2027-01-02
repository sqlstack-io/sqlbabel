//! `float_round_tens`: ClickHouse's SQL for rounding a floating-point number to tens, hundreds and so on.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its `round` takes halves of a decimal away from zero, unlike those of a floating-point number. From 1e30 on a number is its own answer.
pub(crate) fn float_round_tens(
    tens: u8,
    rounding: Rounding,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, rule, zero) {
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "multiIf(abs(#) < {2}, # * 0, abs(#) < 1e30, toFloat64(toString(round(toDecimal256OrNull(if(abs(#) < 9007199254740992, toString(#), toDecimalString(#, 0)), 30), -{0}))), #)"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::Exact, ZeroSign::Dropped) => {
            "multiIf(abs(#) < 1e30, toFloat64(toString(round(toDecimal256OrNull(if(abs(#) < 9007199254740992, toString(#), toDecimalString(#, 0)), 30), -{0}))), #)"
        }
        (Rounding::HalfAwayFromZero, DecimalsRule::ShortestText, ZeroSign::Dropped) => {
            "ifNull(toFloat64(toString(round(toDecimal256OrNull(toString(#), 30), -{0}))), #)"
        }
        (Rounding::TowardZero, DecimalsRule::Exact, ZeroSign::Kept) => {
            "multiIf(abs(#) < 9007199254740992, trunc(# / {1}) * {1}, abs(#) < 1e30, toFloat64(toString(trunc(toDecimal256OrNull(toDecimalString(#, 0), 0), -{0}))), #)"
        }
        (Rounding::HalfToEven, rule, ZeroSign::Dropped)
            if rule == DecimalsRule::ShortestText || rule == DecimalsRule::Exact && tens == 1 =>
        {
            "ifNull(toFloat64(toString(roundBankers(toDecimal256OrNull(toString(#), 30), -{0}))), #)"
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
