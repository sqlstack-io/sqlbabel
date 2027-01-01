//! Whole numbers: alone, and beside a decimal.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::exact::rounds_past::rounds_past;
use sqlbabel_tree::operations::models::{
    DecimalType, Operation, Operator, PastRounding, PastType, Rounding, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::models::Kind;

/// Answers grow to the next size up, but no further than this many bits.
const LARGEST_GROWN: u16 = 64;

/// `+`, `-` or `*` of two whole numbers. The answer is signed when either side is, and for every subtract. One its type does not hold wraps round without an error.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    (left, left_type): (Node, WholeType),
    (right, right_type): (Node, WholeType),
) -> (Node, Kind) {
    let result = WholeType {
        bits: grown(left_type.bits.max(right_type.bits)),
        signed: left_type.signed || right_type.signed || operator == Operator::Subtract,
    };
    let node = Node::Operation {
        operation: Operation::WholeArithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            past: past(operator, left_type, right_type, result),
        },
        operands: vec![left, right],
    };
    (node, Kind::Whole(result))
}

/// A minus sign. A signed type is kept, and its smallest value comes back unchanged. An unsigned one takes the next signed size.
pub(crate) fn whole_negate(value: Node, kind: WholeType) -> (Node, Kind) {
    let result = WholeType {
        bits: if kind.signed {
            kind.bits
        } else {
            grown(kind.bits)
        },
        signed: true,
    };
    let node = Node::Operation {
        operation: Operation::WholeNegate {
            value: kind,
            result,
            past: past(Operator::Subtract, kind, kind, result),
        },
        operands: vec![value],
    };
    (node, Kind::Whole(result))
}

/// Rounding, which keeps the type. An answer it does not hold is wrong, without an error: a signed one wraps round, and an unsigned one is the multiple below. More zeros than the type can round to are not read: ClickHouse then answers 0.
pub(crate) fn whole_round(
    node: Node,
    value: WholeType,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let most = digits_of_whole(value).ok_or(Unread::UnsupportedTypes)?;
    if digits < 0 && digits.unsigned_abs() >= most {
        return Err(Unread::Unsupported);
    }
    let past = match (rounds_past(value, digits, rounding), value.signed) {
        (false, _) => PastRounding::Error,
        (true, true) => PastRounding::Wraps,
        (true, false) => PastRounding::MultipleBelow,
    };
    let node = Node::Operation {
        operation: Operation::WholeRound {
            value,
            digits,
            rounding,
            result: value,
            past,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Whole(value)))
}

/// The two types when both sides are whole numbers and one is a column or an answer.
pub(crate) fn whole_sides(left: Kind, right: Kind) -> Option<(WholeType, WholeType)> {
    match (left, right) {
        (Kind::Whole(left), Kind::Whole(right) | Kind::WholeNumber(_, right))
        | (Kind::WholeNumber(_, left), Kind::Whole(right)) => Some((left, right)),
        _ => None,
    }
}

/// A whole number beside a decimal, in that decimal's storage. One too large for it fails. Anything else is left as it is.
pub(crate) fn beside_decimal(
    (node, kind): (Node, Kind),
    other: Kind,
) -> Result<(Node, Kind), Unread> {
    let (Kind::Whole(value), Kind::Decimal(decimal)) = (kind, other) else {
        return Ok((node, kind));
    };
    let digits = digits_of_whole(value).ok_or(Unread::UnsupportedTypes)?;
    let result = DecimalType {
        precision: digits.min(stored_digits(decimal.precision)?),
        scale: 0,
    };
    let node = Node::Operation {
        operation: Operation::WholeToDecimal { value, result },
        operands: vec![node],
    };
    Ok((node, Kind::Decimal(result)))
}

/// Wrapping is only said where some answer can do it.
fn past(operator: Operator, left: WholeType, right: WholeType, result: WholeType) -> PastType {
    if exact_whole(operator, left, right).is_some_and(|exact| holds_whole(result, exact)) {
        PastType::Error
    } else {
        PastType::Wraps
    }
}

/// The next size up, to 64 bits.
pub(crate) fn grown(bits: u16) -> u16 {
    if bits < LARGEST_GROWN {
        bits.saturating_mul(2)
    } else {
        bits
    }
}
