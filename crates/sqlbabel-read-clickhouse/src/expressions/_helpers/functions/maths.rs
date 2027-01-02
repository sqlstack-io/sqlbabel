//! `hypot`, `log1p`, `erf`, `erfc`, `tgamma`, `lgamma` and `exp2`.

use sqlbabel_tree::operations::models::{
    FloatSource, FloatWidth, MathsFunction, MathsRules, NumberType, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::numbers::float::{is_long, to_float};
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point, and only `hypot` takes no whole number of more than 64 bits. `lgamma` can be off by more than 2 beside a whole number below zero, so it is read only for an operand that cannot be below zero.
pub(crate) fn maths(
    function: MathsFunction,
    sides: Vec<(Node, Kind)>,
) -> Result<(Node, Kind), Unread> {
    if function == MathsFunction::LongSide && sides.iter().any(|(_, kind)| is_long(*kind)) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let rules = MathsRules {
        function,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: match function {
            MathsFunction::Gamma(_) => 6,
            MathsFunction::LogGamma(_) | MathsFunction::ErrorFunctionRest => 3,
            _ => 1,
        },
    };
    let operands = sides
        .into_iter()
        .map(|(node, kind)| to_float(node, kind, width))
        .collect::<Result<Vec<_>, _>>()?;
    if matches!(function, MathsFunction::LogGamma(_)) && !operands.iter().all(is_never_below_zero) {
        return Err(Unread::Unsupported);
    }
    let node = Node::Operation {
        operation: Operation::Maths(rules),
        operands,
    };
    Ok((node, Kind::Float(width)))
}

/// Whether `node` is an absolute value, a square root, a number written without a minus sign, or made from an unsigned column.
fn is_never_below_zero(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number >= 0,
        Node::Value(Value::Decimal(number)) => number.unscaled >= 0,
        Node::Value(Value::Double(number)) => f64::from_bits(number.bits).is_sign_positive(),
        Node::Operation {
            operation: Operation::FloatAbsolute(_) | Operation::SquareRoot(_),
            ..
        } => true,
        Node::Operation {
            operation: Operation::ToFloat { value, .. },
            operands,
        } => {
            matches!(value, FloatSource::Exact(NumberType::Whole(whole)) if !whole.signed)
                || operands.iter().all(is_never_below_zero)
        }
        _ => false,
    }
}
