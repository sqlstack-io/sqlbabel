//! Where Databricks may answer without noticing a failure.

use sqlbabel_tree::operations::models::{Hides, Operation};
use sqlbabel_tree::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::failures::overflows_after_null::overflows_after_null;
use sqlbabel_tree::tree::main::failures::overflows_beside_zero::overflows_beside_zero;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. Databricks does not work one side out when the query defines the other as NULL, or when it works the query out before it runs and one it comes to first is NULL. A number written in the query is never NULL. In the same places, beside NULL, or beside a zero that the query turns into NULL, it does not notice that the left side of a divide or remainder is too large. Nor, where the left one is NULL, that the right side of a `/` is. Both were seen only on a row written in the query, never on a stored table.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let hidden = (can_fail_unnoticed(&left) && !is_written_number(&right))
        || (can_fail_unnoticed(&right) && !is_written_number(&left))
        || overflows_beside_zero(operation, &left, &right)
        || (!matches!(
            operation,
            Operation::WholeDivide { .. } | Operation::Remainder { .. }
        ) && overflows_after_null(operation, &left, &right));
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
