//! `read_decimal`: a number written with a decimal point or an exponent, without rounding it.

use crate::tree::constants::{MAX_DIGITS, MAX_SCALE};
use crate::tree::models::{DecimalConstant, Unread};

/// `text` when it is digits around one point, such as `1.50`, `.5` or `5.`, or digits with an exponent, such as `1.5e3`. Its decimals are the ones written, less the exponent. Anything else is not read, nor are more digits than every warehouse can hold.
pub fn read_decimal(text: &str) -> Result<DecimalConstant, Unread> {
    let (number, exponent) = match text.split_once(['e', 'E']) {
        Some((number, exponent)) => {
            let exponent: i16 = exponent.parse().map_err(|_| Unread::Unsupported)?;
            (number, Some(exponent))
        }
        None => (text, None),
    };
    let (whole, fraction) = match number.split_once('.') {
        Some(sides) => sides,
        None if exponent.is_some() => (number, ""),
        None => return Err(Unread::Unsupported),
    };
    let mut digits = format!("{whole}{fraction}");
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let written = i64::try_from(fraction.len()).map_err(|_| Unread::Unsupported)?;
    let decimals = written - i64::from(exponent.unwrap_or(0));
    let zeros = usize::try_from(-decimals).unwrap_or(0);
    if zeros > MAX_DIGITS {
        return Err(Unread::Unsupported);
    }
    digits.push_str(&"0".repeat(zeros));
    let scale = u8::try_from(decimals.max(0)).map_err(|_| Unread::Unsupported)?;
    if scale > MAX_SCALE || digits.trim_start_matches('0').len() > MAX_DIGITS {
        return Err(Unread::Unsupported);
    }
    Ok(DecimalConstant {
        unscaled: digits.parse().map_err(|_| Unread::Unsupported)?,
        scale,
    })
}
