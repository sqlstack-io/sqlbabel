//! Where BigQuery may answer without noticing a failure.

use sqlbabel_tree::operations::models::{Hides, Operation};
use sqlbabel_tree::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::failures::overflows_after_null::overflows_after_null;
use sqlbabel_tree::tree::main::failures::overflows_beside_zero::overflows_beside_zero;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// `operation` on `left` and `right`. BigQuery does not work one side out when it knows that the other is NULL in every row, or in a small query when the left one is NULL. A number written in the query is never NULL. In the same places, beside NULL, or beside a zero that the query turns into NULL, it does not notice that the left side of a `/` or `MOD` is too large. For `/` that was seen only on a row written in the query, never on a stored table. Nor does it notice, where the left one is NULL, that the right side of a divide or `MOD` is, which for `/` was also seen on a stored table of one row. A `DIV` or `MOD` of two whole numbers has no mark for that.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let hidden = (can_fail_unnoticed(&left) && !is_written_number(&right))
        || (can_fail_unnoticed(&right) && !is_written_number(&left))
        || (!matches!(operation, Operation::WholeDivide { .. })
            && overflows_beside_zero(operation, &left, &right))
        || overflows_after_null(operation, &left, &right);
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
