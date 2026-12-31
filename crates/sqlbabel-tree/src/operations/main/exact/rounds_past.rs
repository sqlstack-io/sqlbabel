//! `rounds_past`: whether rounding a whole number can give one its type does not hold.

use crate::operations::models::{Rounding, WholeType};

/// Whether some value of `kind`, rounded to `digits`, is outside `kind`. That happens first at either end. Neither end is ever a multiple of ten, so rounding away from zero there always passes it. Past 38 zeros it is not worked out, and only cutting off is said never to do it.
pub fn rounds_past(kind: WholeType, digits: i8, rounding: Rounding) -> bool {
    if digits >= 0 {
        return false;
    }
    let Some(unit) = 10_u128.checked_pow(u32::from(digits.unsigned_abs())) else {
        return rounding != Rounding::TowardZero;
    };
    let size = kind.bits - u16::from(kind.signed);
    let past_low = (0..size).fold(1, |rest: u128, _| rest * 2 % unit);
    let past_high = past_low - 1;
    match rounding {
        Rounding::TowardZero => false,
        Rounding::Up => true,
        Rounding::Down => kind.signed,
        Rounding::HalfAwayFromZero | Rounding::HalfToEven => {
            past_high * 2 >= unit || (kind.signed && past_low * 2 >= unit)
        }
    }
}
