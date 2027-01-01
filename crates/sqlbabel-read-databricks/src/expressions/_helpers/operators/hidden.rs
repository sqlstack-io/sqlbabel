//! Where Databricks may answer without noticing a failure.

use sqlbabel_tree::operations::models::{Hides, NumberType, Operation};
use sqlbabel_tree::tree::main::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::is_written_number::is_written_number;
use sqlbabel_tree::tree::main::overflows_after_null::overflows_after_null;
use sqlbabel_tree::tree::main::overflows_beside_zero::overflows_beside_zero;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. Databricks does not work one side out when the query defines the other as NULL, or when it works the query out before it runs and one it comes to first is NULL. A number written in the query is never NULL. In the same places, beside NULL, or beside a zero that the query turns into NULL, it does not notice that the left side of a divide or remainder of two whole numbers is too large. Nor, where the left one is NULL, that the right side of `/` is.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let hidden = (can_fail_unnoticed(&left) && !is_written_number(&right))
        || (can_fail_unnoticed(&right) && !is_written_number(&left))
        || (divides_wholes(operation) && overflows_beside_zero(operation, &left, &right))
        || (matches!(operation, Operation::ExactDivide { .. })
            && overflows_after_null(operation, &left, &right));
    let node = Node::Operation {
        operation,
        operands: vec![left, right],
    };
    if !hidden {
        return node;
    }
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNull),
        operands: vec![node],
    }
}

/// Whether `operation` is a whole-number divide or a remainder of two whole numbers.
fn divides_wholes(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::WholeDivide {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            ..
        } | Operation::Remainder {
            dividend: NumberType::Whole(_),
            divisor: NumberType::Whole(_),
            ..
        }
    )
}
