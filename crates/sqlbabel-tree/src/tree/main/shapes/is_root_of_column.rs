//! `is_root_of_column`: whether a node is a floating-point square root of a column alone.

use crate::operations::models::{FloatSource, Operation};
use crate::tree::models::Node;

/// Whether it is, also where the column is turned into floating point first.
pub fn is_root_of_column(node: &Node) -> bool {
    let Node::Operation {
        operation: Operation::SquareRoot(_),
        operands,
    } = node
    else {
        return false;
    };
    match operands.as_slice() {
        [Node::Column(_)] => true,
        [
            Node::Operation {
                operation:
                    Operation::ToFloat {
                        value: FloatSource::Exact(_),
                        ..
                    },
                operands,
            },
        ] => matches!(operands.as_slice(), [Node::Column(_)]),
        _ => false,
    }
}
