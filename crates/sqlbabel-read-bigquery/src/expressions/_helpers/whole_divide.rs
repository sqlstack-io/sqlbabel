//! `DIV` and `MOD`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::models::{NumberType, OnZero, Operation, RemainderSign};
use sqlbabel_tree::tree::main::can_divide_by_zero::can_divide_by_zero;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::arithmetic::BIGNUMERIC;
use crate::expressions::_helpers::divide::{NUMERIC, decimal, is_numeric};
use crate::expressions::_helpers::round::is_plain;
use crate::expressions::_helpers::whole::whole_sides;
use crate::expressions::models::Kind;

/// Which of the two a query asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The quotient, cut to a whole number.
    WholeDivide,
    /// What is left, with this sign.
    Remainder(RemainderSign),
}

/// What `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(Asked, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Function(call) if is_plain(call, "DIV") => {
            (Asked::WholeDivide, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "MOD") => (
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

/// Two whole numbers answer in an INT64. Otherwise the answer is a NUMERIC when both sides fit one, and a BIGNUMERIC when not.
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
    let result = match (dividend, divisor) {
        (NumberType::Whole(left), NumberType::Whole(right)) => {
            NumberType::Whole(if left.bits < right.bits { right } else { left })
        }
        _ => {
            let fits = |side| exact_decimal(side).is_some_and(is_numeric);
            NumberType::Decimal(if fits(dividend) && fits(divisor) {
                NUMERIC
            } else {
                BIGNUMERIC
            })
        }
    };
    let operation = match asked {
        Asked::WholeDivide => Operation::WholeDivide {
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
