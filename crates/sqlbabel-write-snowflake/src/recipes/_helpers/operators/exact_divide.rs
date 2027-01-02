//! `exact_divide`: Snowflake's SQL for an exact divide.

use sqlbabel_tree::operations::main::exact::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Negative numbers of 128 bits, which no Snowflake type holds all of.
pub(crate) const LONG: (&str, &str) = ("-", "");
/// The decimals Snowflake does not widen a whole number to before a divide.
const DROPPED_SCALE: u8 = 6;
/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The most of them after the point.
const MAX_SCALE: u8 = 37;

/// Snowflake's own divide when it keeps the wanted decimals, which rounds once. Otherwise the divide keeps enough decimals that rounding a second time is safe. Snowflake keeps the dividend's decimals once there are 12, so the dividend is widened to ask for them. `None` when that needs more than 38 digits.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    if rounding == Rounding::HalfAwayFromZero {
        let own = (dividend.scale..=MAX_PRECISION.checked_sub(whole)?.min(MAX_SCALE))
            .find(|scale| own_scale(*scale) == result.scale && !is_dropped(dividend.scale, *scale));
        if let Some(scale) = own {
            let divide = divided(whole.checked_add(scale)?, scale, divisor);
            return Some(cast(divide, result.precision, result.scale));
        }
    }
    let decimals = settled_decimals(dividend, divisor, result.scale)?
        .max(dividend.scale)
        .max(12);
    let digits = whole.checked_add(decimals)?;
    if decimals > MAX_SCALE || digits.checked_add(divisor.scale)? > MAX_PRECISION {
        return None;
    }
    let mut divide = divided(digits, decimals, divisor);
    let rounded = match rounding {
        Rounding::Down | Rounding::Up => return None,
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
        Rounding::HalfToEven => {
            divide.insert(0, Piece::Sql("ROUND("));
            divide.extend([
                Piece::Sql(", "),
                Piece::Number(result.scale.into()),
                Piece::Sql(", 'HALF_TO_EVEN')"),
            ]);
            divide
        }
    };
    Some(cast(rounded, result.precision, result.scale))
}

/// Whether Snowflake ignores the cast that widens a dividend from `declared` decimals to `scale`. It does so when a whole number is cast to 6 decimals and divided by another whole number.
fn is_dropped(declared: u8, scale: u8) -> bool {
    declared == 0 && scale == DROPPED_SCALE
}

/// The decimals Snowflake's own divide keeps when the dividend has `scale` of them.
pub(crate) fn own_scale(scale: u8) -> u8 {
    scale.max(scale.saturating_add(6).min(12))
}

/// The dividend, widened to `digits` digits and `scale` decimals, over the divisor.
fn divided(digits: u8, scale: u8, divisor: DecimalType) -> Vec<Piece> {
    let mut divide = cast(vec![Piece::Operand(0)], digits, scale);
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
        Piece::Sql(" AS NUMBER("),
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
