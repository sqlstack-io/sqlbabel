//! `exact_divide`: PostgreSQL's SQL for an exact divide.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The divide keeps as many extra decimals as the divisor has digits. No other answer is then close enough to a rounding point to cross it, so rounding a second time is safe. PostgreSQL keeps at least the dividend's decimals, so the dividend is widened to ask for them.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let decimals = result
        .scale
        .checked_add(divisor.precision)?
        .max(dividend.scale);
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    let mut divide = vec![Piece::Sql(match rounding {
        Rounding::HalfAwayFromZero => "ROUND(",
        Rounding::TowardZero => "TRUNC(",
        Rounding::HalfToEven => return None,
    })];
    divide.extend(cast(
        vec![Piece::Operand(0)],
        whole.checked_add(decimals)?,
        decimals,
    ));
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    divide.extend([
        Piece::Sql(", "),
        Piece::Number(result.scale.into()),
        Piece::Sql(")"),
    ]);
    Some(cast(divide, result.precision, result.scale))
}

/// PostgreSQL's own divide. The casts keep each side's decimals, which it reads, and keep a whole number from being divided as an integer.
pub(crate) fn numeric_divide(dividend: DecimalType, divisor: DecimalType) -> Vec<Piece> {
    let mut divide = cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale);
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    divide
}

/// `value` as an exact number of `precision` digits, `scale` of them after the point.
fn cast(value: Vec<Piece>, precision: u8, scale: u8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMERIC("),
        Piece::Number(precision.into()),
        Piece::Sql(","),
        Piece::Number(scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
