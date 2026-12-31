//! `MOD` and `%`: what a divide leaves.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderSign,
};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

use crate::expressions::_helpers::round::is_plain;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;

/// The two sides of a remainder. Snowflake has no whole-number divide of its own.
pub(crate) fn asked(expression: &Expression) -> Option<(&Expression, &Expression)> {
    match expression {
        Expression::Mod(sides) => Some((&sides.left, &sides.right)),
        Expression::Function(call) if is_plain(call, "MOD") => match call.args.as_slice() {
            [left, right] => Some((left, right)),
            _ => None,
        },
        _ => None,
    }
}

/// The answer's type holds both sides. Past 38 digits Snowflake fails on lining them up even when the answer is small, so that is not read. Nor is a floating-point one.
pub(crate) fn remainder(
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
    on_zero: OnZero,
) -> Result<(Node, ColumnType), Unread> {
    let (ColumnType::Decimal(dividend), ColumnType::Decimal(divisor)) = (left_kind, right_kind)
    else {
        return Err(Unread::UnsupportedTypes);
    };
    let whole = |side: DecimalType| side.precision.saturating_sub(side.scale);
    let scale = dividend.scale.max(divisor.scale);
    let result = DecimalType {
        precision: whole(dividend).max(whole(divisor)).saturating_add(scale),
        scale,
    };
    if result.precision > MAX_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
    let operation = Operation::Remainder {
        dividend: NumberType::Decimal(dividend),
        divisor: NumberType::Decimal(divisor),
        result: NumberType::Decimal(result),
        sign: RemainderSign::Dividend,
        on_zero,
    };
    Ok((node(operation, left, right)?, ColumnType::Decimal(result)))
}

/// The node, or a refusal when a side can divide by zero itself: whether that goes unnoticed here was not measured.
fn node(operation: Operation, left: Node, right: Node) -> Result<Node, Unread> {
    if can_divide_by_zero(&left) || can_divide_by_zero(&right) {
        return Err(Unread::Unsupported);
    }
    Ok(Node::Operation {
        operation,
        operands: vec![left, right],
    })
}
