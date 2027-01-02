//! A replacement for NaN that fails although no row needs it.

use sqlbabel_tree::operations::models::{
    BelowZero, ExtremeOf, FloatOnZero, Operation, PastFloat, WorkedOut,
};
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::REPLACEMENT_FAILS;

/// What is refused about a replacement whose failure would count on one of the two warehouses only. ClickHouse can work out both sides for every row, and so does its own function. PostgreSQL works out a part without a column before it reads a row.
pub(crate) fn fails_unneeded(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Option<&'static str> {
    let (Operation::FloatReplace { worked_out, .. }, [_, replacement]) = (operation, operands)
    else {
        return None;
    };
    let differs = match (worked_out, warehouse) {
        (WorkedOut::WhenNeeded, Warehouse::Postgres) => can_fail_without_column(replacement),
        (WorkedOut::WhenNeeded, Warehouse::ClickHouse) => can_fail(replacement),
        (WorkedOut::WhenNeeded, _) | (WorkedOut::Always, Warehouse::ClickHouse) => false,
        (WorkedOut::Always, _) => can_fail(replacement),
    };
    differs.then_some(REPLACEMENT_FAILS)
}

/// Whether `node`, or anything inside it, can fail for some numbers. Only what never does in floating point is left out.
fn can_fail(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let never = match operation {
        Operation::FloatArithmetic { past, .. } => *past == PastFloat::InfinityOrZero,
        Operation::FloatDivide { on_zero, past, .. } => {
            *past == PastFloat::InfinityOrZero
                && (!matches!(on_zero, FloatOnZero::Error | FloatOnZero::ErrorUnlessNan)
                    || operands.get(1).is_some_and(is_nonzero_number))
        }
        Operation::FloatNegate(_)
        | Operation::FloatAbsolute(_)
        | Operation::FloatSign { .. }
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::FloatReplace { .. }
        | Operation::SquareRoot(BelowZero::Nan | BelowZero::Null)
        | Operation::ToFloat { .. }
        | Operation::Extreme {
            value: ExtremeOf::Float { .. },
            ..
        } => true,
        _ => false,
    };
    !never || operands.iter().any(can_fail)
}

/// Whether a part of `node` that no column is in can fail.
fn can_fail_without_column(node: &Node) -> bool {
    if has_column(node) {
        matches!(node, Node::Operation { operands, .. } if operands.iter().any(can_fail_without_column))
    } else {
        can_fail(node)
    }
}

fn has_column(node: &Node) -> bool {
    match node {
        Node::Column(_) => true,
        Node::Value(_) => false,
        Node::Operation { operands, .. } => operands.iter().any(has_column),
    }
}
