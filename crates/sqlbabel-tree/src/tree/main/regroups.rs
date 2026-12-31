//! `regroups`: whether Databricks may work out two whole-number steps in another order.

use crate::operations::models::{Operation, Operator, PastType};
use crate::tree::models::{Node, Value};

/// Whether `outer` is an add or subtract around another, or a multiply around another, and one of the two is NULL past its type. On a stored table Databricks turns `try_add(a, 1) + 1` into `a + 2`, which fails where the safe one is NULL, and `try_add(1, a + 1)` too, which is NULL where `a + 1` fails.
#[must_use]
pub fn regroups(outer: Operator, past: PastType, sides: &[Node]) -> bool {
    sides.iter().filter_map(step_in).any(|(inner, inner_past)| {
        (past == PastType::Null || inner_past == PastType::Null)
            && (inner == Operator::Multiply) == (outer == Operator::Multiply)
    })
}

/// The add, subtract or multiply that `side` is once Databricks has left out each `* 1` and `+ 0`. A minus sign that is NULL past its type is written there as a subtract.
fn step_in(side: &Node) -> Option<(Operator, PastType)> {
    let Node::Operation {
        operation,
        operands,
    } = side
    else {
        return None;
    };
    match (operation, operands.as_slice()) {
        (Operation::MayHideFailure(_), [marked]) => step_in(marked),
        (Operation::WholeArithmetic { operator, past, .. }, [left, right]) => {
            let own = (*operator, *past);
            if may_be_left_out(*operator, right) {
                step_in(left).or(Some(own))
            } else if may_be_left_out(*operator, left) {
                step_in(right).or(Some(own))
            } else {
                Some(own)
            }
        }
        (
            Operation::WholeNegate {
                past: PastType::Null,
                ..
            },
            _,
        ) => Some((Operator::Subtract, PastType::Null)),
        _ => None,
    }
}

/// Whether `side` is, or may be worked out as, the number that changes nothing.
fn may_be_left_out(operator: Operator, side: &Node) -> bool {
    match (operator, side) {
        (Operator::Subtract, _) => false,
        (Operator::Add, Node::Value(value)) => *value == Value::Integer(0),
        (Operator::Multiply, Node::Value(value)) => *value == Value::Integer(1),
        (_, side) => !has_column(side),
    }
}

fn has_column(node: &Node) -> bool {
    match node {
        Node::Operation { operands, .. } => operands.iter().any(has_column),
        Node::Value(_) => false,
        _ => true,
    }
}
