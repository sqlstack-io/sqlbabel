//! `float_on_zero`: what a zero divisor does in floating point, from what the SQL around it asks for.

use crate::operations::models::{FloatOnZero, OnZero};

/// The rule `asked` names, or the warehouse's `own` where the SQL asks for none.
#[must_use]
pub fn float_on_zero(asked: OnZero, own: FloatOnZero) -> FloatOnZero {
    match asked {
        OnZero::Error | OnZero::ErrorEvenIfDividendNull => own,
        OnZero::Null | OnZero::NullOrTooLarge => FloatOnZero::Null,
        OnZero::Zero | OnZero::ZeroOrTooLarge => FloatOnZero::Zero,
        OnZero::ZeroEvenIfDivisorNull => FloatOnZero::ZeroEvenIfDivisorNull,
    }
}
