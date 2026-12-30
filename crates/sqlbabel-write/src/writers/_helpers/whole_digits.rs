//! `whole_digits`: how large a divide's answer can get.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};

/// The most digits before the point in `dividend / divisor`, for any values of those types but zero, once it is rounded to `decimals`. Rounding adds a digit when it carries 99.95 up to 100.0. `None` when a `u8` cannot count them.
pub(crate) fn whole_digits(
    dividend: DecimalType,
    divisor: DecimalType,
    decimals: u8,
    rounding: Rounding,
) -> Option<u8> {
    let carries =
        rounding != Rounding::TowardZero && dividend.scale > divisor.scale.saturating_add(decimals);
    dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?
        .checked_add(u8::from(carries))
}
