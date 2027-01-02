//! `float_sides`: where the numbers in a floating-point operation need no conversion written.

use sqlbabel_tree::operations::models::{
    FloatSource, FloatWidth, NumberType, Operation, ToFloatRule,
};
use sqlbabel_tree::tree::models::{DoubleConstant, Node, Value};
use sqlbabel_tree::writing::models::Warehouse;

/// The most digits a decimal has when every way of rounding it to 64 bits agrees.
const AGREED_PRECISION: u8 = 15;
/// The most digits that always fit in 64 bits, where ClickHouse rounds them only once.
const ONCE_ROUNDED_PRECISION: u8 = 19;
/// The most bits of a whole number ClickHouse adds to, takes from or multiplies by a floating-point one.
const ONCE_ROUNDED_BITS: u16 = 64;

/// `operands` without each conversion `warehouse` makes by itself, which it does only beside a floating-point number. One conversion is enough for the other side to follow.
pub(crate) fn without_conversions(operands: Vec<Node>, warehouse: Warehouse) -> Vec<Node> {
    let mut sides: Vec<Node> = operands;
    for position in 0..sides.len() {
        let beside_float = sides.len() > 1
            && sides
                .iter()
                .enumerate()
                .any(|(other, side)| other != position && is_float(side, warehouse));
        if let Some(side) = sides.get_mut(position)
            && let Some(shorter) = shorter(side, warehouse, beside_float)
        {
            *side = shorter;
        }
    }
    if let [first, second] = sides.as_mut_slice()
        && is_conversion(first)
        && is_conversion(second)
        && let Some(shorter) = shorter(second, warehouse, true)
    {
        *second = shorter;
    }
    sides
}

/// `operands` of a greatest or a least without each conversion `warehouse` makes by itself. ClickHouse makes none there. Where NaN is not `usual`, the sides are compared, or written with their signs changed, and only a floating-point 0 has a sign to change. Then only a number written in the query is written shorter.
pub(crate) fn extreme_without_conversions(
    operands: Vec<Node>,
    usual: bool,
    warehouse: Warehouse,
) -> Vec<Node> {
    if warehouse != Warehouse::ClickHouse && usual {
        return without_conversions(operands, warehouse);
    }
    with_short_numbers(operands, warehouse)
}

/// `operands` with each number written in the query written shorter, and every other conversion kept.
pub(crate) fn with_short_numbers(operands: Vec<Node>, warehouse: Warehouse) -> Vec<Node> {
    operands
        .into_iter()
        .map(|side| shorter(&side, warehouse, false).unwrap_or(side))
        .collect()
}

/// Whether `warehouse` takes `node` to be floating point. Beside an exact number, BigQuery takes a number written in the query to be exact too, whatever its sign.
fn is_float(node: &Node, warehouse: Warehouse) -> bool {
    match node {
        Node::Value(_) => warehouse != Warehouse::BigQuery,
        Node::Operation {
            operation: Operation::FloatNegate(_),
            operands,
        } => operands.iter().all(|operand| is_float(operand, warehouse)),
        _ => !is_conversion(node),
    }
}

fn is_conversion(node: &Node) -> bool {
    matches!(
        node,
        Node::Operation {
            operation: Operation::ToFloat { .. },
            ..
        }
    )
}

/// The same number without its conversion, or `None` when it has to stay.
fn shorter(node: &Node, warehouse: Warehouse, beside_float: bool) -> Option<Node> {
    let Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands,
    } = node
    else {
        return None;
    };
    let [number] = operands.as_slice() else {
        return None;
    };
    let bare_decimal = !matches!(warehouse, Warehouse::BigQuery | Warehouse::ClickHouse);
    let by_itself = beside_float && converts_itself(*value, *width, *rule, warehouse);
    match number {
        Node::Value(Value::Decimal(_)) if !(by_itself && bare_decimal) => {
            constant(number, *width, *rule)
        }
        Node::Value(Value::Integer(_)) if !by_itself => constant(number, *width, *rule),
        _ => by_itself.then(|| number.clone()),
    }
}

/// Whether `warehouse` rounds a `value` beside a floating-point number of this width as `rule` says.
fn converts_itself(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
    warehouse: Warehouse,
) -> bool {
    match (value, width) {
        (FloatSource::Single, FloatWidth::Double) => true,
        (FloatSource::Exact(NumberType::Decimal(decimal)), FloatWidth::Double) => {
            match (warehouse, rule) {
                (Warehouse::ClickHouse, ToFloatRule::Nearest) => {
                    decimal.precision <= AGREED_PRECISION
                }
                (Warehouse::ClickHouse, ToFloatRule::DigitsThenDivide) => {
                    decimal.precision <= ONCE_ROUNDED_PRECISION
                }
                (Warehouse::ClickHouse, ToFloatRule::LongDigitsThenDivide)
                | (_, ToFloatRule::Nearest) => true,
                (_, ToFloatRule::DigitsThenDivide | ToFloatRule::LongDigitsThenDivide) => false,
            }
        }
        (FloatSource::Exact(NumberType::Whole(whole)), FloatWidth::Double) => {
            warehouse != Warehouse::ClickHouse || whole.bits <= ONCE_ROUNDED_BITS
        }
        (FloatSource::Double, _) => false,
        (_, FloatWidth::Single) => warehouse == Warehouse::DuckDb,
    }
}

/// A number written in the query, rounded to 64 bits here.
fn constant(number: &Node, width: FloatWidth, rule: ToFloatRule) -> Option<Node> {
    if width != FloatWidth::Double || rule != ToFloatRule::Nearest {
        return None;
    }
    let text = match number {
        Node::Value(Value::Integer(whole)) => whole.to_string(),
        Node::Value(Value::Decimal(decimal)) => format!("{}e-{}", decimal.unscaled, decimal.scale),
        _ => return None,
    };
    let Ok(nearest) = text.parse::<f64>() else {
        return None;
    };
    Some(Node::Value(Value::Double(DoubleConstant {
        bits: nearest.to_bits(),
    })))
}
