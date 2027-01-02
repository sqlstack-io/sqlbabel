//! `power_is_exact`: whether PostgreSQL's power of a decimal is always the exact one.

use crate::operations::constants::SURE_POWER_DIGITS;
use crate::operations::models::DecimalType;

/// Whether every `value` to the power of `exponent` is a whole number or has at most 16 digits.
pub fn power_is_exact(value: DecimalType, exponent: u8) -> bool {
    value.scale == 0 || exponent.saturating_mul(value.precision) <= SURE_POWER_DIGITS
}
