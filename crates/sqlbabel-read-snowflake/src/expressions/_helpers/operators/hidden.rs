//! Where Snowflake may answer without noticing a failure.

use sqlbabel_tree::operations::models::{Hides, Operation, Operator, Steps};
use sqlbabel_tree::tree::main::failures::answers_on_zero::answers_on_zero;
use sqlbabel_tree::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::failures::overflows_after_null::overflows_after_null;
use sqlbabel_tree::tree::main::failures::overflows_beside_zero::overflows_beside_zero;
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;

/// `operation` on `left` and `right`. Snowflake does not work one side out when it knows that the other is NULL in every row or, in a multiply of decimals, zero in every row. A number written in the query is never NULL. In a query of one row it does not notice either, beside a divisor that is NULL or that the query turns into NULL, that the other side is too large for the 128 bits it holds 38 digits in.
pub(crate) fn between(operation: Operation, left: Node, right: Node) -> Node {
    let sides = if answers_on_zero(operation) {
        [held_in_128(left), held_in_128(right)]
    } else {
        [left, right]
    };
    let [left, right] = sides;
    let multiplies = matches!(
        operation,
        Operation::Arithmetic {
            operator: Operator::Multiply,
            ..
        }
    );
    let hides = |side: &Node| !is_nonzero_number(side) && (multiplies || !is_written_number(side));
    let hidden = (can_fail_unnoticed(&left) && hides(&right))
        || (can_fail_unnoticed(&right) && hides(&left))
        || overflows_beside_zero(operation, &left, &right)
        || overflows_after_null(operation, &left, &right);
    let node = Node::Operation {
        operation,
        operands: vec![left, right],
    };
    if !hidden {
        return node;
    }
    Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideZeroOrNull),
        operands: vec![node],
    }
}

/// `node` with every add, subtract and multiply of 38 digits in it held in 128 bits. Beside a divisor that becomes NULL it matters whether a number of 39 digits fails.
fn held_in_128(node: Node) -> Node {
    let Node::Operation {
        mut operation,
        operands,
    } = node
    else {
        return node;
    };
    if let Operation::Arithmetic { result, steps, .. } = &mut operation
        && result.precision == MAX_PRECISION
        && *steps == Steps::Exact
    {
        *steps = Steps::HeldIn128;
    }
    Node::Operation {
        operation,
        operands: operands.into_iter().map(held_in_128).collect(),
    }
}
