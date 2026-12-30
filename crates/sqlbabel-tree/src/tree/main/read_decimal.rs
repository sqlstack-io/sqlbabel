//! `read_decimal`: a number written with a decimal point, without rounding it.

use crate::tree::constants::{MAX_DIGITS, MAX_SCALE};
use crate::tree::models::{DecimalConstant, Unread};

/// `text` when it is digits around one point, such as `1.50`, `.5` or `5.`. Anything else is not read, nor are more digits than every warehouse can hold.
pub fn read_decimal(text: &str) -> Result<DecimalConstant, Unread> {
    let (whole, fraction) = text.split_once('.').ok_or(Unread::Unsupported)?;
    let digits = format!("{whole}{fraction}");
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let scale = u8::try_from(fraction.len()).map_err(|_| Unread::Unsupported)?;
    if scale > MAX_SCALE || digits.trim_start_matches('0').len() > MAX_DIGITS {
        return Err(Unread::Unsupported);
    }
    Ok(DecimalConstant {
        unscaled: digits.parse().map_err(|_| Unread::Unsupported)?,
        scale,
    })
}
