//! `exact_divide`: Databricks's SQL for an exact divide.

use sqlbabel_tree::operations::main::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// Databricks's own divide when it keeps the wanted decimals, which rounds once. Otherwise the divide keeps enough decimals that rounding a second time is safe. Databricks picks a divide's decimals from the divisor's precision, so the divisor is widened to ask for them. `None` when that needs more than 38 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfAwayFromZero {
        let own = (divisor.precision..=MAX_PRECISION)
            .find(|digits| own_scale(dividend, *digits, divisor.scale) == Some(result.scale));
        if let Some(digits) = own {
            let divide = divided(dividend, digits, divisor.scale);
            return Some(cast(divide, result.precision, result.scale));
        }
    }
    let wanted = settled_decimals(dividend, divisor, result.scale)?;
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
    let mut divide = divided(dividend, precision, divisor.scale);
    let rounded = match rounding {
        Rounding::Down | Rounding::Up => return None,
        Rounding::HalfAwayFromZero => divide,
        Rounding::TowardZero => cut_off(divide, result.scale),
        Rounding::HalfToEven => {
            divide.insert(0, Piece::Sql("BROUND("));
            divide.extend([
                Piece::Sql(", "),
                Piece::Number(result.scale.into()),
                Piece::Sql(")"),
            ]);
            divide
        }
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

/// The decimals Databricks's own divide keeps when the divisor has `digits` digits.
fn own_scale(dividend: DecimalType, digits: u8, divisor_scale: u8) -> Option<u8> {
    let whole = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor_scale)?;
    let scale = dividend.scale.checked_add(digits)?.checked_add(1)?.max(6);
    if whole.checked_add(scale)? <= MAX_PRECISION {
        Some(scale)
    } else {
        Some(MAX_PRECISION.saturating_sub(whole).max(6))
    }
}

/// The dividend over the divisor, whose type is widened to `digits` digits.
fn divided(dividend: DecimalType, digits: u8, divisor_scale: u8) -> Vec<Piece> {
    let mut divide = cast(vec![Piece::Operand(0)], dividend.precision, dividend.scale);
    divide.push(Piece::Sql(" / "));
    divide.extend(cast(vec![Piece::Operand(1)], digits, divisor_scale));
    divide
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

/// Zero as a `kind`, so that nothing beside it changes type.
pub(crate) fn zero(kind: DecimalType) -> Vec<Piece> {
    cast(vec![Piece::Number(0)], kind.precision, kind.scale)
}
