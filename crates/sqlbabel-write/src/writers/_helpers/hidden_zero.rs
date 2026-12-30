//! Where a divide by zero that went unnoticed would end as an ordinary number.

use sqlbabel_tree::operations::models::{FloatOnZero, Hides, Operation, Operator};
use sqlbabel_tree::tree::models::Node;

/// Whether `operation` can turn a zero on one side into an ordinary number or infinity. Every operation is listed, so a new one has to be decided.
pub(crate) fn changes_zero(operation: Operation) -> bool {
    match operation {
        Operation::Arithmetic { operator, .. }
        | Operation::WholeArithmetic { operator, .. }
        | Operation::FloatArithmetic { operator, .. } => operator != Operator::Multiply,
        Operation::FloatDivide { on_zero, .. } => on_zero == FloatOnZero::InfinityOrNan,
        Operation::ExactDivide { .. }
        | Operation::Round { .. }
        | Operation::Negate(_)
        | Operation::WholeNegate { .. }
        | Operation::WholeToDecimal { .. }
        | Operation::FloatNegate(_)
        | Operation::ToFloat { .. }
        | Operation::MayHideDivideByZero(_) => false,
    }
}

/// Whether `node`, or anything inside it, is a multiply that may give zero without noticing a divide by zero. NULL, the other answer it may give, stays NULL whatever is done to it.
pub(crate) fn can_hide_as_zero(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let multiplies = |inside: &Node| {
        matches!(
            inside,
            Node::Operation {
                operation: Operation::Arithmetic {
                    operator: Operator::Multiply,
                    ..
                },
                ..
            }
        )
    };
    (matches!(
        operation,
        Operation::MayHideDivideByZero(Hides::BesideZeroOrNull)
    ) && operands.iter().any(multiplies))
        || operands.iter().any(can_hide_as_zero)
}
