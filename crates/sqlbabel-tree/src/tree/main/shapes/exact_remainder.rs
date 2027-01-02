//! `exact_remainder`: the digits a remainder can have.

use crate::operations::models::{DecimalType, RemainderSign};

/// The smallest decimal that holds what is left of `dividend` after `divisor`, for all their values. It is never larger than the divisor, nor than the dividend unless a negative one becomes positive.
pub fn exact_remainder(
    dividend: DecimalType,
    divisor: DecimalType,
    sign: RemainderSign,
) -> Option<DecimalType> {
    let (own, other) = (
        dividend.precision.checked_sub(dividend.scale)?,
        divisor.precision.checked_sub(divisor.scale)?,
    );
    let whole = match sign {
        RemainderSign::Dividend => own.min(other),
        RemainderSign::NeverNegative
        | RemainderSign::NegativeWhenBothAre
        | RemainderSign::NegativeWhenBothAreOrWraps => other,
    };
    let scale = dividend.scale.max(divisor.scale);
    Some(DecimalType {
        precision: whole.checked_add(scale)?.max(1),
        scale,
    })
}
