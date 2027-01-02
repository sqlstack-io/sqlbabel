//! `DIV` and `MOD`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::models::{
    NumberType, OnZero, Operation, RemainderFails, RemainderSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::whole::whole_sides;
use crate::expressions::_helpers::operators::arithmetic::BIGNUMERIC;
use crate::expressions::_helpers::operators::divide::{NUMERIC, decimal, is_numeric};
use crate::expressions::_helpers::operators::hidden::between;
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
            fails: RemainderFails::Never,
        },
    };
    let kind = match result {
        NumberType::Decimal(kind) => Kind::Decimal(kind),
        NumberType::Whole(kind) => Kind::Whole(kind),
    };
    Ok((between(operation, left, right), kind))
}

/// Whether one side is a `DIV` or `MOD` of two columns that fails on zero, and the other a column of the same type, or a number written beside whole ones. Decimals are all a plain NUMERIC: no other type was measured.
pub(crate) fn is_beside_divide(left: &(Node, Kind), right: &(Node, Kind)) -> bool {
    let fits = |(divide, _): &(Node, Kind), (other, kind): &(Node, Kind)| match sides_of(divide) {
        Some((NumberType::Whole(_), NumberType::Whole(_))) => {
            !matches!(other, Node::Operation { .. })
                && matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..))
        }
        Some(sides) => {
            sides == (NumberType::Decimal(NUMERIC), NumberType::Decimal(NUMERIC))
                && matches!((other, kind), (Node::Column(_), Kind::Decimal(NUMERIC)))
        }
        None => false,
    };
    fits(left, right) || fits(right, left)
}

/// The types of the two columns that `node` divides, when it is a `DIV` or `MOD` that fails on zero.
fn sides_of(node: &Node) -> Option<(NumberType, NumberType)> {
    match node {
        Node::Operation {
            operation:
                Operation::WholeDivide {
                    dividend,
                    divisor,
                    on_zero: OnZero::Error,
                    ..
                }
                | Operation::Remainder {
                    dividend,
                    divisor,
                    on_zero: OnZero::Error,
                    ..
                },
            operands,
        } if matches!(operands.as_slice(), [Node::Column(_), Node::Column(_)]) => {
            Some((*dividend, *divisor))
        }
        _ => None,
    }
}

/// The type `kind` is divided as beside `other`, one of which is a decimal.
fn number(kind: Kind, other: Kind) -> Option<NumberType> {
    match (kind, other) {
        (Kind::Whole(whole), Kind::Decimal(_)) => Some(NumberType::Whole(whole)),
        _ => decimal(kind, other).map(NumberType::Decimal),
    }
}
