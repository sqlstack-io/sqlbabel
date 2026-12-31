//! `regroups`: whether Databricks may work out two whole-number steps in another order.

use crate::operations::models::{Operation, Operator, PastType};
use crate::tree::models::Node;

/// Whether `outer` is an add or subtract around a safe one, or a multiply around a safe one. On a stored table Databricks turns `try_add(a, 1) + 1` into `a + 2`, which fails where the safe one is NULL.
#[must_use]
pub fn regroups(outer: Operator, sides: &[Node]) -> bool {
    sides.iter().any(|side| {
        matches!(
            side,
            Node::Operation {
                operation: Operation::WholeArithmetic {
                    operator,
                    past: PastType::Null,
                    ..
                },
                ..
            } if (*operator == Operator::Multiply) == (outer == Operator::Multiply)
        )
    })
}
