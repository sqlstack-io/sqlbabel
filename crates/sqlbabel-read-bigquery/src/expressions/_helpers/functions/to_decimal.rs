//! A cast of an exact number to a BIGNUMERIC.

use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::models::{CastNull, NumberType, Rounding};
use sqlbabel_tree::tree::main::to_decimal;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::arithmetic::BIGNUMERIC;
use crate::expressions::models::Kind;

/// The type's name, which the parser also gives `BIGDECIMAL`.
const NAME: &str = "BIGNUMERIC";

/// What is cast, if `expression` is such a cast. A BIGNUMERIC holds every INT64 and every NUMERIC, so `SAFE_CAST` does the same. It does not hide a failure inside what is cast.
pub(crate) fn asked(expression: &Expression) -> Option<&Expression> {
    let (Expression::Cast(cast) | Expression::TryCast(cast)) = expression else {
        return None;
    };
    let DataType::Custom { name } = &cast.to else {
        return None;
    };
    (cast.format.is_none()
        && cast.default.is_none()
        && cast.inferred_type.is_none()
        && name == NAME)
        .then_some(&cast.this)
}

pub(crate) fn to_decimal((node, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let value = match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => NumberType::Whole(whole),
        Kind::Decimal(decimal) => NumberType::Decimal(decimal),
        Kind::DecimalNumber(_) | Kind::DoubleNumber | Kind::Float(_) | Kind::Other => {
            return Err(Unread::UnsupportedTypes);
        }
    };
    let node = to_decimal::to_decimal(
        (node, value),
        BIGNUMERIC,
        Rounding::HalfAwayFromZero,
        CastNull::Null,
    )
    .ok_or(Unread::UnsupportedTypes)?;
    Ok((node, Kind::Decimal(BIGNUMERIC)))
}
