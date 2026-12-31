//! `exact_result`: the type that holds every answer of an add, a subtract or a multiply.

use crate::operations::models::{DecimalType, Operator};

/// The smallest type with every digit of `left` and `right` put together, however many that is. `None` when a `u8` cannot count them.
pub fn exact_result(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
) -> Option<DecimalType> {
    if operator == Operator::Multiply {
        return Some(DecimalType {
            precision: left.precision.checked_add(right.precision)?,
            scale: left.scale.checked_add(right.scale)?,
        });
    }
    let scale = left.scale.max(right.scale);
    let whole = left
        .precision
        .checked_sub(left.scale)?
        .max(right.precision.checked_sub(right.scale)?);
    Some(DecimalType {
        precision: whole.checked_add(scale)?.checked_add(1)?,
        scale,
    })
}
