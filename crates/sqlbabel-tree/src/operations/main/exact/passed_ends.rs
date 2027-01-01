//! `passed_ends`: which ends of a whole-number type a number can be past.

use crate::operations::models::{NumberType, WholeType};

/// Whether a number of type `value`, without decimals, can be below the smallest number of `kind`, and above the largest.
#[must_use]
pub fn passed_ends(value: NumberType, kind: WholeType) -> [bool; 2] {
    let own = kind.bits.saturating_sub(u16::from(kind.signed));
    match value {
        NumberType::Whole(value) => {
            let bits = value.bits.saturating_sub(u16::from(value.signed));
            [value.signed && (!kind.signed || bits > own), bits > own]
        }
        NumberType::Decimal(value) => {
            let whole = value.precision.saturating_sub(value.scale);
            let is_past = 10_u128
                .checked_pow(whole.into())
                .and_then(|limit| limit.checked_sub(1))
                .map_or(u32::from(own) <= u128::BITS, |largest| {
                    1_u128
                        .checked_shl(own.into())
                        .is_some_and(|limit| largest >= limit)
                });
            [is_past || !kind.signed, is_past]
        }
    }
}
