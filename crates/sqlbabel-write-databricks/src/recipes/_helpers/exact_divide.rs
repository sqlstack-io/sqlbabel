//! `exact_divide`: Databricks's SQL for an exact divide.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// The divide keeps as many extra decimals as the divisor has digits. No other answer is then close enough to a rounding point to cross it, so rounding a second time is safe. Databricks picks a divide's decimals from the divisor's precision, so the divisor is widened to ask for them. `None` when that needs more than 38 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let wanted = result.scale.checked_add(divisor.precision)?;
    let precision = wanted
        .saturating_sub(dividend.scale)
        .saturating_sub(1)
        .max(divisor.precision);
    let decimals = dividend
        .scale
        .checked_add(precision)?
        .checked_add(1)?
        .max(6);
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    if whole.checked_add(divisor.scale)?.checked_add(decimals)? > MAX_PRECISION {
        return None;
    }
    let mut divide = cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale);
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(vec![Piece::Operand(1)], precision, divisor.scale));
    let rounded = match rounding {
        Rounding::HalfAwayFromZero => divide,
        Rounding::TowardZero => cut_off(divide, result.scale),
        Rounding::HalfToEven => return None,
    };
    Some(cast(rounded, result.precision, result.scale))
}

/// `value` without the decimals past `scale`, reading it once.
fn cut_off(value: Vec<Piece>, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("TRANSFORM(ARRAY(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql("), v -> IF(v < 0, CEIL(v, "),
        Piece::Number(scale.into()),
        Piece::Sql("), FLOOR(v, "),
        Piece::Number(scale.into()),
        Piece::Sql(")))[0]"),
    ]);
    pieces
}

/// `value` as an exact number of `precision` digits, `scale` of them after the point.
fn cast(value: Vec<Piece>, precision: u8, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(precision.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
