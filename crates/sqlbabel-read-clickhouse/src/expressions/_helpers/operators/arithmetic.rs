//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, PastType, Steps};
use sqlbabel_tree::tree::main::failures::may_pass_digits::may_pass_digits;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, float_negate, is_float};
use crate::expressions::_helpers::numbers::whole::{
    beside_decimal, whole_arithmetic, whole_negate, whole_sides,
};
use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::models::Kind;

/// The most digits a decimal has in signed 128 bits. One more can wrap round.
const MAX_PRECISION: u8 = 38;

/// The digits 256 bits hold. A column can have them, and `divideDecimal` always does, but no `+`, `-` or `*` of one is read.
const MOST_STORED: u8 = 76;

/// A 38-digit answer can wrap round without an error, which the steps say.
pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if is_float(Some(operator), left_kind, right_kind) {
        return float_arithmetic(operator, (left, left_kind), (right, right_kind));
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        return Ok(whole_arithmetic(
            operator,
            (left, left_type),
            (right, right_type),
        ));
    }
    let (left_own, right_own) = (left_kind, right_kind);
    let (left, left_kind) = beside_decimal((left, left_own), right_own)?;
    let (right, right_kind) = beside_decimal((right, right_own), left_own)?;
    let (Some(left_type), Some(right_type)) = (
        decimal(left_kind, right_kind),
        decimal(right_kind, left_kind),
    ) else {
        return Err(Unread::UnsupportedTypes);
    };
    let storage = match (left_own, right_own) {
        (Kind::Whole(_) | Kind::WholeNumber(..), _) => right_type,
        (_, Kind::Whole(_) | Kind::WholeNumber(..)) => left_type,
        _ if left_type.precision < right_type.precision => right_type,
        _ => left_type,
    };
    let result = answer_type(operator, left_type, right_type, storage)?;
    let node = Node::Operation {
        operation: Operation::Arithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            steps: steps(operator, left_type, right_type, result)?,
        },
        operands: vec![left, right],
    };
    Ok((node, Kind::Decimal(result)))
}

/// Whether `value` can be the smallest number that storage for `stored` digits holds. Adding two numbers of at most that many digits stays inside every storage but the one for 38, whose smallest is -1.7 times 10 to the power 38.
fn may_be_smallest(value: &Node, stored: u8) -> bool {
    if let Node::Operation {
        operation,
        operands,
    } = value
    {
        match *operation {
            Operation::Negate { .. } | Operation::Absolute { .. } => {
                return operands.iter().any(|one| may_be_smallest(one, stored));
            }
            Operation::Arithmetic {
                operator: operator @ (Operator::Add | Operator::Subtract),
                left,
                right,
                ..
            } if stored != MAX_PRECISION => {
                let fits = exact_result(operator, left, right)
                    .is_some_and(|exact| exact.precision <= stored.saturating_add(1));
                return !fits || operands.iter().any(|one| may_pass_digits(one, stored));
            }
            _ => {}
        }
    }
    may_pass_digits(value, stored)
}

/// What changing the sign of `value` does past its type. A calculation can give the smallest number the storage holds, which comes back unchanged.
pub(crate) fn past_of_sign(value: &Node, kind: DecimalType) -> PastType {
    let stored = stored_digits(kind.precision).unwrap_or(MOST_STORED);
    if may_be_smallest(value, stored) {
        PastType::Wraps
    } else {
        PastType::Error
    }
}

/// A minus sign keeps the type.
pub(crate) fn negate((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    if let Kind::Float(width) = kind {
        return Ok(float_negate(value, width));
    }
    if let Kind::Whole(whole) = kind {
        return Ok(whole_negate(value, whole));
    }
    let Kind::Decimal(decimal) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let node = Node::Operation {
        operation: Operation::Negate {
            value: decimal,
            past: past_of_sign(&value, decimal),
        },
        operands: vec![value],
    };
    Ok((node, kind))
}

/// Every decimal, in as many digits as the larger side's storage. ClickHouse calls the answer beside a whole number by the other side's type, but keeps every digit its storage holds, and the next operation works on those.
fn answer_type(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    beside: DecimalType,
) -> Result<DecimalType, Unread> {
    let precision = stored_digits(beside.precision)?;
    let exact = exact_result(operator, left, right).ok_or(Unread::UnsupportedTypes)?;
    if exact.scale > precision {
        return Err(Unread::UnsupportedTypes);
    }
    Ok(DecimalType {
        precision,
        scale: exact.scale,
    })
}

/// Whether some values of these types wrap round on the way: a side that needs more than 38 digits once it has the answer's decimals, or a product that does.
fn steps(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Result<Steps, Unread> {
    if stored_digits(result.precision)? < MAX_PRECISION {
        return Ok(Steps::Exact);
    }
    let digits = if operator == Operator::Multiply {
        left.precision.saturating_add(right.precision)
    } else {
        [left, right]
            .map(|side| {
                side.precision
                    .saturating_add(result.scale.saturating_sub(side.scale))
            })
            .into_iter()
            .max()
            .unwrap_or(0)
    };
    Ok(if digits > MAX_PRECISION {
        Steps::Signed128
    } else {
        Steps::Exact
    })
}

/// The type `kind` has beside `other`. A whole number has as many digits as it needs, but two of them do not make a decimal.
fn decimal(kind: Kind, other: Kind) -> Option<DecimalType> {
    match (kind, other) {
        (Kind::Decimal(kind), _) => Some(kind),
        (Kind::WholeNumber(digits, _), Kind::Decimal(_)) => Some(DecimalType {
            precision: digits,
            scale: 0,
        }),
        _ => None,
    }
}
