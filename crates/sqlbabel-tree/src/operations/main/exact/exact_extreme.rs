//! `exact_extreme`: the type that holds any of several exact numbers.

use crate::operations::main::exact::exact_decimal::exact_decimal;
use crate::operations::models::{DecimalType, NumberType};

/// The smallest decimal with every digit of all these types, however many that is. `None` for no types, and when a `u8` cannot count the digits.
pub fn exact_extreme(kinds: &[NumberType]) -> Option<DecimalType> {
    let decimals = kinds
        .iter()
        .map(|kind| exact_decimal(*kind))
        .collect::<Option<Vec<DecimalType>>>()?;
    let scale = decimals.iter().map(|kind| kind.scale).max()?;
    let whole = decimals
        .iter()
        .map(|kind| kind.precision.saturating_sub(kind.scale))
        .max()?;
    Some(DecimalType {
        precision: whole.checked_add(scale)?,
        scale,
    })
}
