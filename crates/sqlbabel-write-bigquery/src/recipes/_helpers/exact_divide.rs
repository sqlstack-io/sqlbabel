//! `exact_divide`: BigQuery's SQL for an exact divide.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Decimals a BIGNUMERIC holds.
const BIGNUMERIC_SCALE: u8 = 38;
/// Digits a NUMERIC holds before the point.
const NUMERIC_WHOLE: u8 = 29;
/// Decimals a NUMERIC holds.
const NUMERIC_SCALE: u8 = 9;

/// The divide keeps as many extra decimals as the divisor has digits. No other answer is then close enough to a rounding point to cross it, so rounding a second time is safe. A BIGNUMERIC divide keeps 38 decimals. `None` when that is too few.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if result.scale.checked_add(divisor.precision)? > BIGNUMERIC_SCALE {
        return None;
    }
    let round = match rounding {
        Rounding::HalfAwayFromZero => "CAST(ROUND(CAST(",
        Rounding::TowardZero => "CAST(TRUNC(CAST(",
        Rounding::HalfToEven => return None,
    };
    let whole = result.precision.checked_sub(result.scale)?;
    let kind = if whole <= NUMERIC_WHOLE && result.scale <= NUMERIC_SCALE {
        ") AS NUMERIC)"
    } else {
        ") AS BIGNUMERIC)"
    };
    dividend.precision.checked_sub(dividend.scale)?;
    Some(vec![
        Piece::Sql(round),
        Piece::Operand(0),
        Piece::Sql(" AS BIGNUMERIC) / CAST("),
        Piece::Operand(1),
        Piece::Sql(" AS BIGNUMERIC), "),
        Piece::Number(result.scale.into()),
        Piece::Sql(kind),
    ])
}
