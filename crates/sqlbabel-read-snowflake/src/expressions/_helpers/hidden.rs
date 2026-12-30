//! Where Snowflake may answer without noticing a divide by zero.

use sqlbabel_tree::operations::models::{Hides, Operation, Operator};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::main::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. Snowflake does not work one side out when it knows that the other is NULL in every row or, in a multiply of decimals, zero in every row. A number written in the query is never NULL.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let multiplies = matches!(
        operation,
        Operation::Arithmetic {
            operator: Operator::Multiply,
            ..
        }
    );
    let hides = |side: &Node| !is_nonzero_number(side) && (multiplies || !is_written_number(side));
    let hidden = (can_divide_by_zero(&left) && hides(&right))
        || (can_divide_by_zero(&right) && hides(&left));
    let node = Node::Operation {
        operation,
        operands: vec![left, right],
    };
    if !hidden {
        return node;
    }
    Node::Operation {
        operation: Operation::MayHideDivideByZero(Hides::BesideZeroOrNull),
        operands: vec![node],
    }
}
