//! Whole numbers: alone, and beside a decimal.

use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, PastType, WholeType};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;
/// Digits an INTEGER counts as beside a decimal.
const INTEGER_DIGITS: u8 = 10;
/// Digits a BIGINT counts as beside a decimal.
const BIGINT_DIGITS: u8 = 19;
/// Digits a UBIGINT counts as beside a decimal.
const UBIGINT_DIGITS: u8 = 20;

/// `+`, `-` or `*` of two whole numbers, which fails past the answer's type. A signed and an unsigned side make the smallest signed type that holds both; where that is floating point it is not read.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    (left, left_type): (Node, WholeType),
    (right, right_type): (Node, WholeType),
) -> Result<(Node, Kind), Unread> {
    let bits = |side: WholeType| {
        if left_type.signed == right_type.signed || side.signed {
            side.bits
        } else {
            side.bits.saturating_mul(2)
        }
    };
    let result = WholeType {
        bits: bits(left_type).max(bits(right_type)),
        signed: left_type.signed || right_type.signed,
    };
    if result.bits > MAX_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::WholeArithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            past: PastType::Error,
        },
        operands: vec![left, right],
    };
    Ok((node, Kind::Whole(result)))
}

/// A minus sign, which keeps the type and fails past it.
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

/// The two types when both sides are whole numbers and one is a column or an answer.
pub(crate) fn whole_sides(left: Kind, right: Kind) -> Option<(WholeType, WholeType)> {
    match (left, right) {
        (Kind::Whole(left), Kind::Whole(right)) => Some((left, right)),
        (Kind::Whole(left), Kind::WholeNumber(number)) => Some((left, beside(number, left))),
        (Kind::WholeNumber(number), Kind::Whole(right)) => Some((beside(number, right), right)),
        _ => None,
    }
}

/// `value` as a decimal, which is how it is used beside one.
pub(crate) fn as_decimal((node, kind): (Node, Kind)) -> Result<(Node, DecimalType), Unread> {
    match kind {
        Kind::Decimal(decimal) => Ok((node, decimal)),
        Kind::WholeNumber(number) => {
            let precision = if i32::try_from(number).is_ok() {
                INTEGER_DIGITS
            } else {
                BIGINT_DIGITS
            };
            Ok((node, whole_digits(precision)))
        }
        Kind::Whole(value) => {
            let result = whole_digits(match (value.bits, value.signed) {
                (8, _) => 3,
                (16, _) => 5,
                (32, _) => INTEGER_DIGITS,
                (64, true) => BIGINT_DIGITS,
                (64, false) => UBIGINT_DIGITS,
                _ => return Err(Unread::UnsupportedTypes),
            });
            let node = Node::Operation {
                operation: Operation::WholeToDecimal { value, result },
                operands: vec![node],
            };
            Ok((node, result))
        }
        Kind::Other => Err(Unread::UnsupportedTypes),
    }
}

/// A number written in the query takes the other side's type when that holds it, and is otherwise an INTEGER or a BIGINT.
fn beside(number: i64, other: WholeType) -> WholeType {
    let used = i64::BITS
        - if number < 0 {
            number.leading_ones()
        } else {
            number.leading_zeros()
        };
    let fits =
        (other.signed || number >= 0) && used + u32::from(other.signed) <= u32::from(other.bits);
    if fits {
        return other;
    }
    WholeType {
        bits: if i32::try_from(number).is_ok() {
            32
        } else {
            64
        },
        signed: true,
    }
}

fn whole_digits(precision: u8) -> DecimalType {
    DecimalType {
        precision,
        scale: 0,
    }
}
