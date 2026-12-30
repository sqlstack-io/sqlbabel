//! `exact_whole`: the whole-number type that holds every answer of an add, a subtract or a multiply.

use crate::operations::models::{Operator, WholeType};

/// The smallest type that holds `left` and `right` put together, whatever their values. `None` past 256 bits.
pub fn exact_whole(operator: Operator, left: WholeType, right: WholeType) -> Option<WholeType> {
    let signed = left.signed || right.signed || operator == Operator::Subtract;
    let sized = |side: WholeType| {
        side.bits.saturating_add(u16::from(
            signed && !side.signed && operator != Operator::Multiply,
        ))
    };
    let bits = if operator == Operator::Multiply {
        left.bits.saturating_add(right.bits)
    } else {
        sized(left).max(sized(right)).saturating_add(1)
    };
    [8, 16, 32, 64, 128, 256]
        .into_iter()
        .find(|size| bits <= *size)
        .map(|bits| WholeType { bits, signed })
}
