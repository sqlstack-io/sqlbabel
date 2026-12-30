//! Where a known difference stands in for an operation a warehouse has no exact SQL for.

use sqlbabel_tree::operations::main::exact_result::exact_result;
use sqlbabel_tree::operations::main::operation_name::operation_name;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Steps};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::{Piece, Warehouse};

use crate::writers::_helpers::narrowed::{narrowed, on_written_types};
use crate::writers::_helpers::whole_digits::whole_digits;
use crate::writers::constants::{
    FEWEST_DECIMALS, MAX_PRECISION, MOST_DECIMALS, NULL_OVER_ZERO, QUOTIENT_DECIMALS, TOO_LARGE,
    TOO_LARGE_ELSEWHERE, WRAPPED,
};
use crate::writers::models::{Differences, KnownDifference};

/// `node` with each operation `recipe` cannot write replaced by its approved stand-in, if it has one, and each difference that makes, once.
pub(crate) fn settle(
    node: &Node,
    warehouse: Warehouse,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    differences: Differences,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    settle_inside(node, warehouse, recipe, differences, false)
}

/// `inside` is whether another operation uses the answer.
fn settle_inside(
    node: &Node,
    warehouse: Warehouse,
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
        .map(|operand| settle_inside(operand, warehouse, recipe, differences, true))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let mut used: Vec<KnownDifference> = Vec::new();
    for difference in inner.into_iter().flatten() {
        if !used.contains(&difference) {
            used.push(difference);
        }
    }
    let source = *operation;
    let written = on_written_types(source, &operands);
    let stand_in = if recipe(written).is_some() {
        None
    } else {
        null_over_zero(written, recipe)
            .or_else(|| unwrapped(written, recipe))
            .or_else(|| quotient_decimals(written, recipe).filter(|_| alone))
            .or_else(|| {
                let other = narrowed(written, warehouse)?;
                recipe(other).map(|_| (other, TOO_LARGE_ELSEWHERE))
            })
    };
    let operation = match stand_in {
        Some((_, difference))
            if differences == Differences::Refused && difference != TOO_LARGE_ELSEWHERE =>
        {
            return Err(Refusal::OnlyWithDifference {
                operation: operation_name(source),
                difference: difference.name,
            });
        }
        Some((other, difference)) => {
            if !used.contains(&difference) {
                used.push(difference);
            }
            other
        }
        None => written,
    };
    if can_be_too_large(source) && !used.contains(&TOO_LARGE) {
        used.push(TOO_LARGE);
    }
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

/// The same calculation with every step exact, when `recipe` writes that.
fn unwrapped(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::Arithmetic {
        operator,
        left,
        right,
        result,
        steps: Steps::Signed128,
    } = operation
    else {
        return None;
    };
    let other = Operation::Arithmetic {
        operator,
        left,
        right,
        result,
        steps: Steps::Exact,
    };
    recipe(other).map(|_| (other, WRAPPED))
}

/// A PostgreSQL divide with the most decimals that fit, if `recipe` writes that. The caller uses it only for a divide on its own: rounding a small divisor to zero would turn an answer into an error.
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
    let (precision, scale) = (FEWEST_DECIMALS..=MOST_DECIMALS).rev().find_map(|scale| {
        let whole = whole_digits(dividend, divisor, scale, rounding)?;
        let precision = whole.checked_add(scale)?;
        (precision <= MAX_PRECISION).then_some((precision, scale))
    })?;
    let other = Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::Fixed(DecimalType { precision, scale }),
        rounding,
        on_zero,
    };
    recipe(other).map(|_| (other, QUOTIENT_DECIMALS))
}

/// Whether the types allow an answer with more digits than its own type holds.
fn can_be_too_large(operation: Operation) -> bool {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding,
            ..
        } => whole_digits(dividend, divisor, result.scale, rounding)
            .is_none_or(|whole| whole > result.precision.saturating_sub(result.scale)),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            ..
        } => exact_result(operator, left, right).is_none_or(|exact| {
            let carried = u8::from(result.scale < exact.scale);
            exact
                .precision
                .saturating_sub(exact.scale)
                .saturating_add(carried)
                > result.precision.saturating_sub(result.scale)
        }),
        Operation::ExactDivide { .. } | Operation::Negate(_) => false,
    }
}
