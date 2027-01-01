//! `exact_rounded`: the type that holds every answer of a rounding.

use crate::operations::models::{DecimalType, Rounding};

/// The smallest type for a `value` rounded to `digits`. `None` when that rounds away more digits than `value` has before the point.
pub fn exact_rounded(value: DecimalType, digits: i8, rounding: Rounding) -> Option<DecimalType> {
    let whole = value.precision.checked_sub(value.scale)?;
    if digits < 0 && digits.unsigned_abs() > whole {
        return None;
    }
    let kept = u8::try_from(digits).unwrap_or(0);
    let carries = rounding != Rounding::TowardZero && (digits < 0 || kept < value.scale);
    let scale = kept.min(value.scale);
    let precision = whole
        .checked_add(u8::from(carries))?
        .checked_add(scale)?
        .max(1);
    Some(DecimalType { precision, scale })
}
