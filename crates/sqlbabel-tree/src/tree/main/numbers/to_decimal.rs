//! `to_decimal`: an exact number cast to a decimal type that holds it.

use crate::operations::main::exact::exact_decimal::exact_decimal;
use crate::operations::main::exact::exact_rounded::exact_rounded;
use crate::operations::models::{
    CastNull, DecimalType, NumberType, Operation, PastRounding, Rounding,
};
use crate::tree::models::Node;

/// `node`, of type `value`, as `result`, and rounded first where that has fewer decimals. `None` where some value of the type would not fit once it is rounded.
pub fn to_decimal(
    (node, value): (Node, NumberType),
    result: DecimalType,
    rounding: Rounding,
    null: CastNull,
) -> Option<Node> {
    let own = exact_decimal(value)?;
    let Ok(digits) = i8::try_from(result.scale.min(own.scale)) else {
        return None;
    };
    let kept = exact_rounded(own, digits, rounding)?;
    let whole = |kind: DecimalType| kind.precision.saturating_sub(kind.scale);
    if whole(kept) > whole(result) {
        return None;
    }
    let (node, value) = if kept.scale == own.scale {
        (node, value)
    } else {
        let rounded = Node::Operation {
            operation: Operation::Round {
                value: own,
                digits,
                rounding,
                result: kept,
                past: PastRounding::Error,
            },
            operands: vec![node],
        };
        (rounded, NumberType::Decimal(kept))
    };
    Some(Node::Operation {
        operation: Operation::ToDecimal {
            value,
            result,
            null,
        },
        operands: vec![node],
    })
}
