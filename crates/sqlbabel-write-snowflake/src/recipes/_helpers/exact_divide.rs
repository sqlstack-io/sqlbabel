//! `exact_divide`: Snowflake's SQL for an exact divide.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The most of them after the point.
const MAX_SCALE: u8 = 37;

/// The divide keeps as many extra decimals as the divisor has digits. No other answer is then close enough to a rounding point to cross it, so rounding a second time is safe. Snowflake keeps the dividend's decimals once there are 12, so the dividend is widened to ask for them. `None` when that needs more than 38 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let decimals = result
        .scale
        .checked_add(divisor.precision)?
        .max(dividend.scale)
        .max(12);
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    let digits = whole.checked_add(decimals)?;
    if decimals > MAX_SCALE || digits.checked_add(divisor.scale)? > MAX_PRECISION {
        return None;
    }
    let mut divide = cast(vec![Piece::Operand(0)], digits, decimals);
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    let rounded = match rounding {
        Rounding::HalfAwayFromZero => divide,
        Rounding::TowardZero => {
            divide.insert(0, Piece::Sql("TRUNC("));
            divide.extend([
                Piece::Sql(", "),
                Piece::Number(result.scale.into()),
                Piece::Sql(")"),
            ]);
            divide
        }
        Rounding::HalfToEven => return None,
    };
    Some(cast(rounded, result.precision, result.scale))
}

/// `value` as an exact number of `precision` digits, `scale` of them after the point.
fn cast(value: Vec<Piece>, precision: u8, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMBER("),
        Piece::Number(precision.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
