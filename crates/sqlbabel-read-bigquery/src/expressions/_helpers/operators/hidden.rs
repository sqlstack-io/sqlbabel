//! Where BigQuery may answer without noticing a divide by zero.

use sqlbabel_tree::operations::models::{Hides, Operation};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::main::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. BigQuery does not work one side out when it knows that the other is NULL in every row, or in a small query when the left one is NULL. A number written in the query is never NULL.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let hidden = (can_divide_by_zero(&left) && !is_written_number(&right))
        || (can_divide_by_zero(&right) && !is_written_number(&left));
    let node = Node::Operation {
        operation,
        operands: vec![left, right],
    };
    if !hidden {
        return node;
    }
    Node::Operation {
        operation: Operation::MayHideDivideByZero(Hides::BesideNull),
        operands: vec![node],
    }
}
