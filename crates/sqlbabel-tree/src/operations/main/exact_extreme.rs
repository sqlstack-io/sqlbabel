//! `exact_extreme`: the type that holds either of two exact numbers.

use crate::operations::main::exact_decimal::exact_decimal;
use crate::operations::models::{DecimalType, NumberType};

/// The smallest decimal with every digit of both types, however many that is. `None` when a `u8` cannot count them.
pub fn exact_extreme(left: NumberType, right: NumberType) -> Option<DecimalType> {
    let (left, right) = (exact_decimal(left)?, exact_decimal(right)?);
    let scale = left.scale.max(right.scale);
    let whole = left
        .precision
        .checked_sub(left.scale)?
        .max(right.precision.checked_sub(right.scale)?);
    Some(DecimalType {
        precision: whole.checked_add(scale)?,
        scale,
    })
}
