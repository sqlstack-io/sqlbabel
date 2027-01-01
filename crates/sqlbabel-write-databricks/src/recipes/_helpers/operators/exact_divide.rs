//! `exact_divide`: Databricks's SQL for an exact divide.

use sqlbabel_tree::operations::main::exact::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::long_divide::long_divide;

/// Negative numbers of 128 bits, which no Databricks type holds all of.
pub(crate) const LONG: (&str, &str) = ("-", "");
/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// A divide that fails on zero, or one that is NULL there and for an answer too large.
pub(crate) fn divide(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::Fixed(result),
        rounding,
        on_zero,
    } = operation
    else {
        return None;
    };
    if on_zero == OnZero::NullOrTooLarge {
        return try_divide(dividend, divisor, result, rounding);
    }
    exact_divide(dividend, divisor, result, rounding)
        .or_else(|| long_divide(dividend, divisor, result, rounding))
}

/// `try_divide`, which must answer in `result` itself: a cast after it would fail where this gives NULL. `None` when no width of the divisor makes it do that.
fn try_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let whole = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?;
    if result.precision != whole.checked_add(result.scale)?.min(MAX_PRECISION) {
        return None;
    }
    let digits = (divisor.precision..=MAX_PRECISION)
        .find(|digits| own_scale(dividend, *digits, divisor.scale) == Some(result.scale))?;
    let mut pieces = vec![Piece::Sql("try_divide(")];
    pieces.extend(cast(
        vec![Piece::Operand(0)],
        dividend.precision,
        dividend.scale,
    ));
    pieces.push(Piece::Sql(", "));
    pieces.extend(cast(vec![Piece::Operand(1)], digits, divisor.scale));
    pieces.push(Piece::Sql(")"));
    Some(pieces)
}

/// Databricks's own divide when it keeps the wanted decimals, which rounds once. Otherwise the divide keeps enough decimals that rounding a second time is safe. Databricks picks a divide's decimals from the divisor's precision, so the divisor is widened to ask for them. `None` when that needs more than 38 digits.
fn exact_divide(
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
