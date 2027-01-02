//! `marked_zero_sign`: an expression read from BigQuery, marked where it can give a zero the other sign.

use crate::operations::models::Operation;
use crate::tree::main::numbers::changed_by_zero_sign::changed_by_zero_sign;
use crate::tree::main::numbers::loses_zero_sign::loses_zero_sign;
use crate::tree::models::Node;

/// `node`, the whole expression, with that mark around it if it needs one.
pub fn marked_zero_sign(node: Node) -> Node {
    if !(loses_zero_sign(&node) || changed_by_zero_sign(&node)) {
        return node;
    }
    Node::Operation {
        operation: Operation::MayLoseZeroSign,
        operands: vec![node],
    }
}
