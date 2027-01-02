//! `float_round_decimals`: DuckDB's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its `round` rounds the product. `format` rounds the exact number, halves to even, so half a last decimal is added to an exact half first. To even, the text is cast with 17 decimals more than are kept. A number too large for the decimal has no decimals to round.
pub(crate) fn float_round_decimals(
    (width, rounding): (FloatWidth, Rounding),
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfToEven {
        return match (width, rule, zero) {
            (FloatWidth::Double, DecimalsRule::Product, ZeroSign::Kept) => {
                filled_numbers("round_even(#, {0})", &[decimals.into()])
            }
            (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => filled_numbers(
                "coalesce(CAST(round_even(TRY_CAST(CAST(# AS VARCHAR) AS DECIMAL(38, {1})), {0}) AS DOUBLE) + 0, #)",
                &[decimals.into(), u128::from(decimals) + 17],
            ),
            _ => None,
        };
    }
    if rounding == Rounding::TowardZero {
        let is_own =
            (width, rule, zero) == (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept);
        return if is_own {
            Some(vec![
                Piece::Sql("CASE WHEN abs("),
                Piece::Operand(0),
                Piece::Sql(") < 4503599627370496 THEN CAST(format('{:.60f}', "),
                Piece::Operand(0),
                Piece::Sql(")[:-"),
                Piece::Number(61 - u128::from(decimals)),
                Piece::Sql("] AS DOUBLE) ELSE "),
                Piece::Operand(0),
                Piece::Sql(" END"),
            ])
        } else {
            None
        };
    }
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::Product, ZeroSign::Kept) => vec![
            Piece::Sql("round("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("coalesce(CAST(TRY_CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS VARCHAR) AS DECIMAL(38, "),
            Piece::Number(decimals.into()),
            Piece::Sql(")) AS DOUBLE), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("CAST(format('{:."),
            Piece::Number(decimals.into()),
            Piece::Sql("f}', CASE WHEN abs("),
            Piece::Operand(0),
            Piece::Sql(" * "),
            Piece::Number(2_u128.pow(u32::from(decimals) + 1)),
            Piece::Sql(") % 2 = 1 THEN "),
            Piece::Operand(0),
            Piece::Sql(" + sign("),
            Piece::Operand(0),
            Piece::Sql(") * 5e-"),
            Piece::Number(u128::from(decimals) + 1),
            Piece::Sql(" ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END) AS DOUBLE)"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("round("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("round("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(") + 0"),
        ],
        _ => return None,
    };
    Some(pieces)
}
