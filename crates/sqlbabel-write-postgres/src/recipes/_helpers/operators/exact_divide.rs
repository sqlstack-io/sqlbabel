//! `exact_divide`: PostgreSQL's SQL for an exact divide.

use sqlbabel_tree::operations::main::exact::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// What stands before and after the digits of a negative number of 128 bits.
pub(crate) const LONG: (&str, &str) = ("-", "");

/// The divide keeps enough decimals that rounding a second time is safe. PostgreSQL keeps at least the dividend's decimals, so the dividend is widened to ask for them.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let decimals = settled_decimals(dividend, divisor, result.scale)?.max(dividend.scale);
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    let mut own = cast(
        vec![Piece::Operand(0)],
        whole.checked_add(decimals)?,
        decimals,
    );
    own.push(Piece::Sql(" / "));
    own.extend(cast(
        vec![Piece::Operand(1)],
        divisor.precision,
        divisor.scale,
    ));
    let scale = Piece::Number(result.scale.into());
    let divide = match rounding {
        Rounding::HalfAwayFromZero => rounded("ROUND(", own, scale),
        Rounding::Down | Rounding::Up => return None,
        Rounding::TowardZero => rounded("TRUNC(", own, scale),
        Rounding::HalfToEven => {
            let mut pieces = vec![
                Piece::Sql("(SELECT CASE WHEN q * "),
                Piece::Number(10_u128.checked_pow(result.scale.into())?),
                Piece::Sql(" % 2 IN (0.5, -0.5) THEN TRUNC(q, "),
                scale,
                Piece::Sql(") ELSE ROUND(q, "),
                scale,
                Piece::Sql(") END FROM (SELECT "),
            ];
            pieces.extend(own);
            pieces.push(Piece::Sql(" AS q) AS d)"));
            pieces
        }
    };
    Some(cast(divide, result.precision, result.scale))
}

/// `value` through a rounding function that takes the decimals to keep.
fn rounded(function: &'static str, value: Vec<Piece>, scale: Piece) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.extend([Piece::Sql(", "), scale, Piece::Sql(")")]);
    pieces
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

/// Zero as a `kind`, so that nothing beside it changes type.
pub(crate) fn zero(kind: DecimalType) -> Vec<Piece> {
    cast(vec![Piece::Number(0)], kind.precision, kind.scale)
}
