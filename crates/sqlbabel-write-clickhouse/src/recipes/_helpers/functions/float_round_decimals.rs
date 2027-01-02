//! `float_round_decimals`: ClickHouse's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `toDecimalString` rounds the exact number, halves away from zero, and fails past 60 digits. A decimal becomes text before it becomes floating point again, since its own conversion loses the last digit.
pub(crate) fn float_round_decimals(
    (width, rounding): (FloatWidth, Rounding),
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfToEven {
        let is_own = (width, rule, zero)
            == (
                FloatWidth::Double,
                DecimalsRule::ShortestText,
                ZeroSign::Dropped,
            );
        return if is_own {
            filled_numbers(
                "ifNull(toFloat64(toString(roundBankers(toDecimal256OrNull(toString(#), 30), {0}))), #)",
                &[decimals.into()],
            )
        } else {
            None
        };
    }
    if rounding == Rounding::TowardZero {
        let is_own =
            (width, rule, zero) == (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept);
        return if is_own {
            filled_numbers(
                "if(abs(#) < 4503599627370496, toFloat64(left(toDecimalString(#, 60), -{0})), #)",
                &[60 - u128::from(decimals)],
            )
        } else {
            None
        };
    }
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("ifNull(toFloat64(toString(round(toDecimal256OrNull(toString("),
            Piece::Operand(0),
            Piece::Sql("), 30), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 4503599627370496, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")))"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("toFloat32(if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 8388608, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString(toFloat64("),
            Piece::Operand(0),
            Piece::Sql("), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))))"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("toFloat32(if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 8388608, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString(toFloat64("),
            Piece::Operand(0),
            Piece::Sql("), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))) + 0)"),
        ],
        _ => return None,
    };
    Some(pieces)
}
