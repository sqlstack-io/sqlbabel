//! `float_round_decimals`: Databricks's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::main::sql::first_decimal::first_decimal;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// A digit after the point for each decimal kept.
const ZEROS: &str = "000000000";
/// The decimals at which `FORMAT_NUMBER` rounds half of the last one, such as 0.0005 to three, to zero. The number stored for it is a little more than that half, so it goes up.
const LOSES_FIRST_HALF: [u8; 5] = [3, 4, 5, 8, 9];

/// `FORMAT_NUMBER` rounds the exact number, halves to even. Half a last decimal is added to an exact half first, which makes it go away from zero. From 2 to the 52nd on every number is whole or has one binary decimal, and stays as it is.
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
            filled_numbers("BROUND(#, {0})", &[decimals.into()])
        } else {
            None
        };
    }
    if rounding == Rounding::TowardZero {
        let is_own =
            (width, rule, zero) == (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept);
        return if is_own { cut(decimals) } else { None };
    }
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept) => {
            let mut pieces = vec![
                Piece::Sql("CASE WHEN ABS("),
                Piece::Operand(0),
                Piece::Sql(") < 4503599627370496 THEN CAST(FORMAT_NUMBER(CASE WHEN ABS("),
                Piece::Operand(0),
                Piece::Sql(" * "),
                Piece::Number(2_u128.pow(u32::from(decimals) + 1)),
                Piece::Sql(") % 2 = 1"),
            ];
            if LOSES_FIRST_HALF.contains(&decimals) {
                pieces.extend([
                    Piece::Sql(" OR ABS("),
                    Piece::Operand(0),
                    Piece::Sql(") = 5e-"),
                    Piece::Number(u128::from(decimals) + 1),
                ]);
            }
            pieces.extend([
                Piece::Sql(" THEN "),
                Piece::Operand(0),
                Piece::Sql(" + SIGN("),
                Piece::Operand(0),
                Piece::Sql(") * 5e-"),
                Piece::Number(u128::from(decimals) + 1),
                Piece::Sql(" ELSE "),
                Piece::Operand(0),
                Piece::Sql(" END, '0."),
                Piece::Sql(ZEROS.get(..decimals.into())?),
                Piece::Sql("') AS DOUBLE) ELSE "),
                Piece::Operand(0),
                Piece::Sql(" END"),
            ]);
            pieces
        }
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("CASE WHEN ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(") = 0 THEN CAST("),
            Piece::Operand(0),
            Piece::Sql(" * 0 AS FLOAT) ELSE ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(") END"),
        ],
        _ => return None,
    };
    Some(pieces)
}

/// The part after the point times a power of ten is rounded. Its 32-bit number and the rest of it each have few enough digits for an exact product, so the sign of what is left over says whether that is one too far from zero. The decimal is turned into floating point once.
fn cut(decimals: u8) -> Option<Vec<Piece>> {
    first_decimal(
        decimals,
        filled_numbers(
            "CAST(CAST(# AS BIGINT) + CAST(ROUND(# % 1 * {1}) - CASE WHEN ((CAST(CAST(# % 1 AS FLOAT) AS DOUBLE) * {1} - ROUND(# % 1 * {1})) + (# % 1 - CAST(CAST(# % 1 AS FLOAT) AS DOUBLE)) * {1}) * # < 0 THEN SIGN(#) ELSE 0 END AS DECIMAL(10, 0)) * CAST(1e-{0} AS DECIMAL({0}, {0})) AS DOUBLE)",
            &[decimals.into(), 10_u128.pow(decimals.into())],
        )?,
    )
}
