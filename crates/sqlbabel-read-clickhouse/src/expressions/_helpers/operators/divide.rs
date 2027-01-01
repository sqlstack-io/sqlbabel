//! `/` and `divideDecimal` between two numbers.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{
    DecimalType, DivideResult, OnZero, Operation, Rounding, Steps,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_operation, is_float};
use crate::expressions::models::Kind;

/// The digits of every `divideDecimal` answer.
const DIVIDE_DECIMAL_PRECISION: u8 = 76;

/// `/`, which cuts off after the dividend's decimals. ClickHouse first writes the dividend with the divisor's decimals added. A dividend that no longer fits its storage fails, or in 38 digits gives a wrong number, so one that can be that large is not read. Nor is a whole number that does not fit that storage, which always fails. The answer has as many digits as the storage, except that dividing by a whole number keeps the dividend's type.
pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if is_float(None, left_kind, right_kind) && on_zero != OnZero::Null {
        return float_operation(None, (left, left_kind), (right, right_kind));
    }
    let Kind::Decimal(dividend) = left_kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let (divisor, stored, precision) = match right_kind {
        Kind::Decimal(divisor) => {
            let stored = stored_digits(dividend.precision.max(divisor.precision))?;
            (divisor, stored, stored)
        }
        Kind::WholeNumber(digits, _) => (
            DecimalType {
                precision: digits,
                scale: 0,
            },
            stored_digits(dividend.precision)?,
            dividend.precision,
        ),
        Kind::Whole(_) | Kind::Float(_) | Kind::DoubleList | Kind::Other => {
            return Err(Unread::UnsupportedTypes);
        }
    };
    if divisor.scale > dividend.scale
        || divisor.precision > stored
        || most_digits(&left, dividend)
            .precision
            .saturating_add(divisor.scale)
            > stored
    {
        return Err(Unread::UnsupportedTypes);
    }
    let result = DecimalType {
        precision,
        scale: dividend.scale,
    };
    let node = Node::Operation {
        operation: Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::TowardZero,
            on_zero,
        },
        operands: vec![left, right],
    };
    Ok((node, Kind::Decimal(result)))
}

/// The digits an answer of type `declared` can really have. ClickHouse calls every sum 9, 18 or 38 digits long, however short its two sides are.
fn most_digits(node: &Node, declared: DecimalType) -> DecimalType {
    let Node::Operation {
        operation:
            Operation::Arithmetic {
                operator,
                left,
                right,
                steps: Steps::Exact,
                ..
            },
        operands,
    } = node
    else {
        return declared;
    };
    let [first, second] = operands.as_slice() else {
        return declared;
    };
    exact_result(
        *operator,
        most_digits(first, *left),
        most_digits(second, *right),
    )
    .filter(|exact| exact.scale == declared.scale && exact.precision < declared.precision)
    .unwrap_or(declared)
}

/// `divideDecimal`, which keeps `decimals`, or as many as the operand with more. Its answer's type has 76 digits, but the operation asks only for as many as the largest answer can have.
pub(crate) fn divide_decimal(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    decimals: Option<u8>,
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let (Kind::Decimal(dividend), Kind::Decimal(divisor)) = (left_kind, right_kind) else {
        return Err(Unread::UnsupportedTypes);
    };
    let scale = decimals.unwrap_or(dividend.scale.max(divisor.scale));
    let precision = dividend
        .precision
        .saturating_sub(dividend.scale)
        .saturating_add(divisor.scale)
        .saturating_add(scale);
    if precision > DIVIDE_DECIMAL_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(DecimalType { precision, scale }),
            rounding: Rounding::TowardZero,
            on_zero,
        },
        operands: vec![left, right],
    };
    let kind = Kind::Decimal(DecimalType {
        precision: DIVIDE_DECIMAL_PRECISION,
        scale,
    });
    Ok((node, kind))
}

/// The digits of the storage a decimal of `digits` digits takes.
pub(crate) fn stored_digits(digits: u8) -> Result<u8, Unread> {
    [9, 18, 38]
        .into_iter()
        .find(|stored| digits <= *stored)
        .ok_or(Unread::UnsupportedTypes)
}
