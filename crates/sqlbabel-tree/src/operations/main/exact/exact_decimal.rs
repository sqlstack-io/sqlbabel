//! `exact_decimal`: an exact number's type counted in digits.

use crate::operations::main::exact::digits_of_whole::digits_of_whole;
use crate::operations::models::{DecimalType, NumberType};

/// The decimal that holds every value of `kind`. `None` for a whole-number size no warehouse has.
pub fn exact_decimal(kind: NumberType) -> Option<DecimalType> {
    match kind {
        NumberType::Decimal(decimal) => Some(decimal),
        NumberType::Whole(whole) => Some(DecimalType {
            precision: digits_of_whole(whole)?,
            scale: 0,
        }),
    }
}
