//! `float_round_decimals`: BigQuery's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `ROUND` rounds the exact number, which is right where the product is a half, and everywhere else the product is rounded and divided again. Halves to even go through a BIGNUMERIC, which holds every binary decimal that matters here.
pub(crate) fn float_round_decimals(
    (width, rounding): (FloatWidth, Rounding),
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfToEven {
        let is_own =
            (width, rule, zero) == (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Dropped);
        return if is_own {
            filled_numbers(
                "IF(ABS(#) < 1e38, CAST(ROUND(CAST(# AS BIGNUMERIC), {0}, 'ROUND_HALF_EVEN') AS FLOAT64), #)",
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
            filled_numbers("TRUNC(#, {0})", &[decimals.into()])
        } else {
            None
        };
    }
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::Product, ZeroSign::Kept) => vec![
            Piece::Sql("IFNULL(IF(ABS(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(") - TRUNC(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql("))) = 0.5, ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql("), SAFE_DIVIDE(ROUND(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(")), "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(")), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        _ => return None,
    };
    Some(pieces)
}
