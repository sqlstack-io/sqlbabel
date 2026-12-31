//! Whole numbers: alone, and beside a decimal.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::models::{
    DecimalType, Operation, Operator, PastRounding, PastType, Rounding, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// `+`, `-` or `*` of two whole numbers. Databricks answers in the wider side's type, and fails past it.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    (left, left_type): (Node, WholeType),
    (right, right_type): (Node, WholeType),
    past: PastType,
) -> (Node, Kind) {
    let result = if left_type.bits < right_type.bits {
        right_type
    } else {
        left_type
    };
    let node = between(
        Operation::WholeArithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            past,
        },
        left,
        right,
    );
    (node, Kind::Whole(result))
}

/// A minus sign, which keeps the type and fails on its smallest value.
pub(crate) fn whole_negate(value: Node, kind: WholeType) -> (Node, Kind) {
    let node = Node::Operation {
        operation: Operation::WholeNegate {
            value: kind,
            result: kind,
            past: PastType::Error,
        },
        operands: vec![value],
    };
    (node, Kind::Whole(kind))
}

/// Rounding to `result`, which fails past it. More zeros than the type can round to are not read.
pub(crate) fn whole_round(
    (node, value): (Node, WholeType),
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Result<(Node, Kind), Unread> {
    let most = digits_of_whole(value).ok_or(Unread::UnsupportedTypes)?;
    if digits < 0 && digits.unsigned_abs() >= most {
        return Err(Unread::Unsupported);
    }
    let node = Node::Operation {
        operation: Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Whole(result)))
}

/// The two types when both sides are whole numbers and one is a column or an answer.
pub(crate) fn whole_sides(left: Kind, right: Kind) -> Option<(WholeType, WholeType)> {
    match (left, right) {
        (Kind::Whole(left), Kind::Whole(right) | Kind::WholeNumber(_, right))
        | (Kind::WholeNumber(_, left), Kind::Whole(right)) => Some((left, right)),
        _ => None,
    }
}

/// A whole number beside a decimal, as the decimal Databricks makes of it. Anything else is left as it is.
pub(crate) fn beside_decimal(
    (node, kind): (Node, Kind),
    other: Kind,
) -> Result<(Node, Kind), Unread> {
    let (Kind::Whole(value), Kind::Decimal(_)) = (kind, other) else {
        return Ok((node, kind));
    };
    let (node, result) = whole_as_decimal(node, value)?;
    Ok((node, Kind::Decimal(result)))
}

/// A whole number as the decimal Databricks makes of it.
pub(crate) fn whole_as_decimal(
    node: Node,
    value: WholeType,
) -> Result<(Node, DecimalType), Unread> {
    let result = decimal_of_whole(value).ok_or(Unread::UnsupportedTypes)?;
    let node = Node::Operation {
        operation: Operation::WholeToDecimal { value, result },
        operands: vec![node],
    };
    Ok((node, result))
}

/// The decimal type a whole number takes beside a decimal. A BIGINT takes one digit more than it needs.
pub(crate) fn decimal_of_whole(value: WholeType) -> Option<DecimalType> {
    let precision = match value.bits {
        8 => 3,
        16 => 5,
        32 => 10,
        64 => 20,
        _ => return None,
    };
    Some(DecimalType {
        precision,
        scale: 0,
    })
}
