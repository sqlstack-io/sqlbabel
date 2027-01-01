//! A cast of an exact number to a `numeric` of more than 38 digits.

use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::models::{CastNull, DecimalType, NumberType, Rounding};
use sqlbabel_tree::tree::main::numbers::to_decimal;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most digits that every warehouse's decimals hold.
const SHORT: u8 = 38;

/// What is cast and the type, if `expression` is such a cast.
pub(crate) fn asked(expression: &Expression) -> Option<(&Expression, DecimalType)> {
    let Expression::Cast(cast) = expression else {
        return None;
    };
    let DataType::Decimal {
        precision: Some(precision),
        scale,
        ..
    } = cast.to
    else {
        return None;
    };
    let (Ok(precision), Ok(scale)) = (u8::try_from(precision), u8::try_from(scale.unwrap_or(0)))
    else {
        return None;
    };
    let result = DecimalType { precision, scale };
    (cast.format.is_none()
        && cast.default.is_none()
        && result.precision > SHORT
        && result.scale <= result.precision)
        .then_some((&cast.this, result))
}

/// PostgreSQL rounds halves away from zero.
pub(crate) fn to_decimal(
    (node, kind): (Node, Kind),
    result: DecimalType,
) -> Result<(Node, Kind), Unread> {
    let value = match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => NumberType::Whole(whole),
        Kind::Decimal(decimal) => NumberType::Decimal(decimal),
        _ => return Err(Unread::UnsupportedTypes),
    };
    let node = to_decimal::to_decimal(
        (node, value),
        result,
        Rounding::HalfAwayFromZero,
        CastNull::Null,
    )
    .ok_or(Unread::UnsupportedTypes)?;
    Ok((node, Kind::Decimal(result)))
}
