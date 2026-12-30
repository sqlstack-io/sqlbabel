//! `float_sides`: where the numbers in a floating-point operation need no conversion written.

use sqlbabel_tree::operations::models::{
    FloatSource, FloatWidth, NumberType, Operation, ToFloatRule,
};
use sqlbabel_tree::tree::models::{DoubleConstant, Node, Value};
use sqlbabel_tree::writing::models::Warehouse;

/// The most digits a decimal has when every way of rounding it to 64 bits agrees.
const AGREED_PRECISION: u8 = 15;

/// `operands` without each conversion `warehouse` makes by itself, which it does only beside a floating-point number.
pub(crate) fn without_conversions(operands: Vec<Node>, warehouse: Warehouse) -> Vec<Node> {
    let mut sides: Vec<Node> = operands;
    for position in 0..sides.len() {
        let beside_float = sides.len() > 1
            && sides
                .iter()
                .enumerate()
                .any(|(other, side)| other != position && !is_conversion(side));
        if let Some(side) = sides.get_mut(position)
            && let Some(shorter) = shorter(side, warehouse, beside_float)
        {
            *side = shorter;
        }
    }
    // when both sides are converted, one conversion is enough for the other to follow
    if let [first, second] = sides.as_mut_slice()
        && is_conversion(first)
        && is_conversion(second)
        && let Some(shorter) = shorter(second, warehouse, true)
    {
        *second = shorter;
    }
    sides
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
                (Warehouse::ClickHouse, ToFloatRule::DigitsThenDivide)
                | (_, ToFloatRule::Nearest) => true,
                (_, ToFloatRule::DigitsThenDivide) => false,
            }
        }
        (FloatSource::Exact(NumberType::Whole(_)), FloatWidth::Double) => true,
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
    let nearest: f64 = text.parse().ok()?;
    Some(Node::Value(Value::Double(DoubleConstant {
        bits: nearest.to_bits(),
    })))
}
