//! Where DuckDB may answer without noticing a failure.

use sqlbabel_tree::operations::models::{Hides, Operation};
use sqlbabel_tree::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. DuckDB does not work out the right side for a block of rows in which the left is always NULL. A number written in the query is never NULL.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let hidden = can_fail_unnoticed(&right) && !is_written_number(&left);
    let node = Node::Operation {
        operation,
        operands: vec![left, right],
    };
    if !hidden {
        return node;
    }
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::AfterNull),
        operands: vec![node],
    }
}
