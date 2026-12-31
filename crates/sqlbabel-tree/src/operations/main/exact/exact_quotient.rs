//! `exact_quotient`: the digits a whole-number divide's answer can have.

use crate::operations::models::DecimalType;

/// The smallest decimal that holds `dividend` over `divisor`, cut to a whole number, for all their values. `None` when that has more than 255 digits.
pub fn exact_quotient(dividend: DecimalType, divisor: DecimalType) -> Option<DecimalType> {
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    Some(DecimalType {
        precision: whole.checked_add(divisor.scale)?.max(1),
        scale: 0,
    })
}
