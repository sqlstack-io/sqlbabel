//! `settled_decimals`: how far to work out a divide that is rounded again.

use crate::operations::models::DecimalType;

/// The fewest decimals to round `dividend / divisor` to first, so that rounding again to `decimals` gives what rounding once would. An answer that is not on a rounding point is at least half of 1 / (divisor's steps * 10^n) from it, where n is the larger of `decimals` and the decimals the dividend has past the divisor's. `None` when a `u8` cannot count them.
pub fn settled_decimals(dividend: DecimalType, divisor: DecimalType, decimals: u8) -> Option<u8> {
    decimals
        .max(dividend.scale.saturating_sub(divisor.scale))
        .checked_add(divisor.precision)
}
