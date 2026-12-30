//! Where a known difference stands in for an operation a warehouse has no exact SQL for.

use sqlbabel_tree::operations::main::operation_name::operation_name;
use sqlbabel_tree::operations::models::{OnZero, Operation};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Piece;

use crate::writers::constants::NULL_OVER_ZERO;
use crate::writers::models::{Differences, KnownDifference};

/// `node` with each operation `recipe` cannot write replaced by its approved stand-in, if it has one, and each difference that makes, once.
pub(crate) fn settle(
    node: &Node,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    differences: Differences,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return Ok((node.clone(), Vec::new()));
    };
    let (operands, inner): (Vec<Node>, Vec<Vec<KnownDifference>>) = operands
        .iter()
        .map(|operand| settle(operand, recipe, differences))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let mut used: Vec<KnownDifference> = Vec::new();
    for difference in inner.into_iter().flatten() {
        if !used.contains(&difference) {
            used.push(difference);
        }
    }
    let operation = match stand_in(*operation) {
        Some((other, difference)) if recipe(*operation).is_none() && recipe(other).is_some() => {
            if differences == Differences::Refused {
                return Err(Refusal::OnlyWithDifference {
                    operation: operation_name(*operation),
                    difference: difference.name,
                });
            }
            if !used.contains(&difference) {
                used.push(difference);
            }
            other
        }
        _ => *operation,
    };
    let settled = Node::Operation {
        operation,
        operands,
    };
    Ok((settled, used))
}

/// The operation that may stand in for this one, and how its answers differ.
fn stand_in(operation: Operation) -> Option<(Operation, KnownDifference)> {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result,
            rounding,
            on_zero: OnZero::ErrorEvenIfDividendNull,
        } => Some((
            Operation::ExactDivide {
                dividend,
                divisor,
                result,
                rounding,
                on_zero: OnZero::Error,
            },
            NULL_OVER_ZERO,
        )),
        Operation::ExactDivide { .. } => None,
    }
}
