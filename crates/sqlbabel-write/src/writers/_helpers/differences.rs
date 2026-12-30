//! Where a known difference stands in for an operation a warehouse has no exact SQL for.

use sqlbabel_tree::operations::main::operation_name::operation_name;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Piece;

use crate::writers::constants::{
    FEWEST_DECIMALS, MAX_PRECISION, MOST_DECIMALS, NULL_OVER_ZERO, QUOTIENT_DECIMALS,
};
use crate::writers::models::{Differences, KnownDifference};

/// `node` with each operation `recipe` cannot write replaced by its approved stand-in, if it has one, and each difference that makes, once.
pub(crate) fn settle(
    node: &Node,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    differences: Differences,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    settle_inside(node, recipe, differences, false)
}

/// `inside` is whether another operation uses the answer.
fn settle_inside(
    node: &Node,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    differences: Differences,
    inside: bool,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return Ok((node.clone(), Vec::new()));
    };
    let alone = !inside
        && !operands
            .iter()
            .any(|operand| matches!(operand, Node::Operation { .. }));
    let (operands, inner): (Vec<Node>, Vec<Vec<KnownDifference>>) = operands
        .iter()
        .map(|operand| settle_inside(operand, recipe, differences, true))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let mut used: Vec<KnownDifference> = Vec::new();
    for difference in inner.into_iter().flatten() {
        if !used.contains(&difference) {
            used.push(difference);
        }
    }
    let stand_in = if recipe(*operation).is_some() {
        None
    } else {
        null_over_zero(*operation, recipe)
            .or_else(|| quotient_decimals(*operation, recipe).filter(|_| alone))
    };
    let operation = match stand_in {
        Some((_, difference)) if differences == Differences::Refused => {
            return Err(Refusal::OnlyWithDifference {
                operation: operation_name(*operation),
                difference: difference.name,
            });
        }
        Some((other, difference)) => {
            if !used.contains(&difference) {
                used.push(difference);
            }
            other
        }
        None => *operation,
    };
    let settled = Node::Operation {
        operation,
        operands,
    };
    Ok((settled, used))
}

/// The same divide with an ordinary error on zero, when `recipe` writes that.
fn null_over_zero(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result,
        rounding,
        on_zero: OnZero::ErrorEvenIfDividendNull,
    } = operation
    else {
        return None;
    };
    let other = Operation::ExactDivide {
        dividend,
        divisor,
        result,
        rounding,
        on_zero: OnZero::Error,
    };
    recipe(other).map(|_| (other, NULL_OVER_ZERO))
}

/// A PostgreSQL divide with the most decimals that fit and that `recipe` writes. The caller uses it only for a divide on its own: rounding a small divisor to zero would turn an answer into an error.
fn quotient_decimals(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::NumericQuotientScale,
        rounding,
        on_zero,
    } = operation
    else {
        return None;
    };
    let whole = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?;
    (FEWEST_DECIMALS..=MOST_DECIMALS).rev().find_map(|scale| {
        let rounds_up = u8::from(dividend.scale > divisor.scale.saturating_add(scale));
        let precision = whole.checked_add(rounds_up)?.checked_add(scale)?;
        let other = Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(DecimalType { precision, scale }),
            rounding,
            on_zero,
        };
        (precision <= MAX_PRECISION && recipe(other).is_some())
            .then_some((other, QUOTIENT_DECIMALS))
    })
}
