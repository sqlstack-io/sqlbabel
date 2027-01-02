//! `multiplyDecimal`, which cuts the exact product off instead of keeping every decimal.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{Operation, Operator, PastRounding, Rounding, Steps};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most digits of a product that every warehouse holds.
const MOST_DIGITS: u8 = 38;

/// The exact product with `decimals` kept, or as many as the side with more of them has. A calculated side can hold more digits than its type says, so only columns are read. ClickHouse gives the answer 76 digits, more than the tree keeps, so nothing around it is read.
pub(crate) fn multiply_decimal(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    decimals: Option<u8>,
) -> Result<(Node, Kind), Unread> {
    let (Kind::Decimal(left_type), Kind::Decimal(right_type)) = (left_kind, right_kind) else {
        return Err(Unread::UnsupportedTypes);
    };
    if !matches!((&left, &right), (Node::Column(_), Node::Column(_))) {
        return Err(Unread::Unsupported);
    }
    let operator = Operator::Multiply;
    let product = exact_result(operator, left_type, right_type).ok_or(Unread::UnsupportedTypes)?;
    let scale = decimals.unwrap_or(left_type.scale.max(right_type.scale));
    if product.precision > MOST_DIGITS || scale > product.scale {
        return Err(Unread::UnsupportedTypes);
    }
    let multiplied = Node::Operation {
        operation: Operation::Arithmetic {
            operator,
            left: left_type,
            right: right_type,
            result: product,
            steps: Steps::Exact,
        },
        operands: vec![left, right],
    };
    if scale == product.scale {
        return Ok((multiplied, Kind::Other));
    }
    let digits = i8::try_from(scale).map_err(|_| Unread::UnsupportedTypes)?;
    let rounding = Rounding::TowardZero;
    let node = Node::Operation {
        operation: Operation::Round {
            value: product,
            digits,
            rounding,
            result: exact_rounded(product, digits, rounding).ok_or(Unread::UnsupportedTypes)?,
            past: PastRounding::Error,
        },
        operands: vec![multiplied],
    };
    Ok((node, Kind::Other))
}
