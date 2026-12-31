//! `div`, `%` and `mod`, and `/` between two whole numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact_quotient::exact_quotient;
use sqlbabel_tree::operations::main::exact_remainder::exact_remainder;
use sqlbabel_tree::operations::models::{NumberType, OnZero, Operation, RemainderSign};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::divide::decimal;
use crate::expressions::_helpers::round::is_plain;
use crate::expressions::_helpers::whole::whole_sides;
use crate::expressions::models::Kind;

/// Which of the two a query asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The quotient, cut to a whole number, as `/` gives it between whole numbers.
    WholeDivide,
    /// The same as a `numeric`, as `div` gives it.
    NumericDivide,
    /// What is left, with this sign.
    Remainder(RemainderSign),
}

/// What `expression` asks for, and its two sides. A `/` is not looked for here, as its meaning depends on the types.
pub(crate) fn asked(expression: &Expression) -> Option<(Asked, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Mod(sides) => {
            return Some((
                Asked::Remainder(RemainderSign::Dividend),
                &sides.left,
                &sides.right,
            ));
        }
        Expression::Function(call) if is_plain(call, "div") => {
            (Asked::NumericDivide, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "mod") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// `/` and a remainder of two whole numbers answer in the wider type. Everything else is a `numeric` that holds every answer.
pub(crate) fn whole_divide(
    asked: Asked,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let (dividend, divisor) = if let Some((left, right)) = whole_sides(left_kind, right_kind) {
        (NumberType::Whole(left), NumberType::Whole(right))
    } else {
        (
            number(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?,
            number(right_kind, left_kind).ok_or(Unread::UnsupportedTypes)?,
        )
    };
    let numeric = || {
        let (left, right) = (exact_decimal(dividend)?, exact_decimal(divisor)?);
        match asked {
            Asked::WholeDivide | Asked::NumericDivide => exact_quotient(left, right),
            Asked::Remainder(sign) => exact_remainder(left, right, sign),
        }
    };
    let result = match (dividend, divisor) {
        (NumberType::Whole(left), NumberType::Whole(right)) if asked != Asked::NumericDivide => {
            NumberType::Whole(if left.bits < right.bits { right } else { left })
        }
        _ => NumberType::Decimal(numeric().ok_or(Unread::UnsupportedTypes)?),
    };
    let operation = match asked {
        Asked::WholeDivide | Asked::NumericDivide => Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        },
        Asked::Remainder(sign) => Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
        },
    };
    let kind = match result {
        NumberType::Decimal(kind) => Kind::Decimal(kind),
        NumberType::Whole(kind) => Kind::Whole(kind),
    };
    Ok((node(operation, left, right)?, kind))
}

/// The type `kind` is divided as beside `other`, one of which is a decimal.
fn number(kind: Kind, other: Kind) -> Option<NumberType> {
    match (kind, other) {
        (Kind::Whole(whole), Kind::Decimal(_)) => Some(NumberType::Whole(whole)),
        _ => decimal(kind, other).map(NumberType::Decimal),
    }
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
