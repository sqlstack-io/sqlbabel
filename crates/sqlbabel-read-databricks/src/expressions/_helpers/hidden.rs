//! Where Databricks may answer without noticing a divide by zero.

use sqlbabel_tree::operations::models::{Hides, Operation};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::main::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. Where Databricks works a query out before it runs, it stops at the first side that is NULL. A divide starts with the right side, and everything else with the left. A number written in the query is never NULL.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let divides = matches!(
        operation,
        Operation::ExactDivide { .. } | Operation::FloatDivide { .. }
    );
    let (first, second) = if divides {
        (&right, &left)
    } else {
        (&left, &right)
    };
    let hidden = can_divide_by_zero(second) && !is_written_number(first);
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
