//! `is_absolute_of_column`: whether a node is the absolute value of a whole-number column alone.

use crate::operations::models::Operation;
use crate::tree::models::Node;

/// Whether it is. It fails on the smallest number of a signed type.
pub fn is_absolute_of_column(node: &Node) -> bool {
    matches!(
        node,
        Node::Operation {
            operation: Operation::WholeAbsolute { .. },
            operands,
        } if matches!(operands.as_slice(), [Node::Column(_)])
    )
}
