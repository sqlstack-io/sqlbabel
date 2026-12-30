//! `/` between two numbers.

use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let Kind::Decimal(dividend) = left_kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let (divisor, digits) = match right_kind {
        Kind::Decimal(divisor) => (divisor, dividend.precision.max(divisor.precision)),
        Kind::WholeNumber(digits) => (
            DecimalType {
                precision: digits,
                scale: 0,
            },
            dividend.precision,
        ),
        Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    if divisor.scale > dividend.scale {
        return Err(Unread::UnsupportedTypes);
    }
    let result = DecimalType {
        precision: stored_digits(digits).ok_or(Unread::UnsupportedTypes)?,
        scale: dividend.scale,
    };
    let node = Node::Operation {
        operation: Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::TowardZero,
            on_zero: OnZero::ErrorEvenIfDividendNull,
        },
        operands: vec![left, right],
    };
    Ok((node, Kind::Decimal(result)))
}

/// The digits of the storage a decimal of `digits` digits takes, which is the answer's type.
fn stored_digits(digits: u8) -> Option<u8> {
    [9, 18, 38].into_iter().find(|stored| digits <= *stored)
}
