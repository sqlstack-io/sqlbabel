//! `float_round_decimals`: Snowflake's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::main::sql::first_decimal::first_decimal;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its `ROUND` gives infinity when the product with a power of ten is too large, so a number without decimals is left as it is. Halves to even need a NUMBER, where the part after the point has room for 30 decimals.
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
                "CASE WHEN ABS(#) < 4503599627370496 THEN TO_DOUBLE(CAST(TRUNC(#) AS NUMBER(38, 0)) + ROUND(CAST(# - TRUNC(#) AS NUMBER(38, 30)), {0}, 'HALF_TO_EVEN')) ELSE # END",
                &[decimals.into()],
            )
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
    let own = (
        FloatWidth::Double,
        DecimalsRule::NearestProduct,
        ZeroSign::Dropped,
    );
    ((width, rule, zero) == own).then(|| {
        vec![
            Piece::Sql("CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") < 4503599627370496 THEN ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(") ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END"),
        ]
    })
}

/// The part after the point has room for 37 decimals in a NUMBER of its own, which tells every 64-bit number from the decimal it is next to.
fn cut(decimals: u8) -> Option<Vec<Piece>> {
    first_decimal(
        decimals,
        filled_numbers(
            "TO_DOUBLE(CAST(TRUNC(#) AS NUMBER(38, 0)) + TRUNC(CAST(# - TRUNC(#) AS NUMBER(38, 37)), {0}))",
            &[decimals.into()],
        )?,
    )
}
