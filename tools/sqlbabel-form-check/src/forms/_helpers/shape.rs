//! A tree as data, so what a requirement expects can be compared with it.

use serde_json::{Value as Json, json};
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Value};

/// `node`, with every option of every operation in it.
pub(crate) fn shape(node: &Node) -> Json {
    match node {
        Node::Value(value) => constant(value),
        Node::Column(column) => match &column.relation {
            Some(relation) => json!({"column": column.name, "relation": relation}),
            None => json!({"column": column.name}),
        },
        Node::Operation {
            operation:
                Operation::ExactDivide {
                    dividend,
                    divisor,
                    result,
                    rounding,
                    on_zero,
                },
            operands,
        } => json!({
            "operation": "exact divide",
            "dividend": decimal(*dividend),
            "divisor": decimal(*divisor),
            "result": match result {
                DivideResult::Fixed(kind) => decimal(*kind),
                DivideResult::NumericQuotientScale => json!("by value"),
            },
            "rounding": match rounding {
                Rounding::HalfAwayFromZero => "half away from zero",
                Rounding::HalfToEven => "half to even",
                Rounding::TowardZero => "toward zero",
            },
            "on_zero": match on_zero {
                OnZero::Error => "error",
                OnZero::ErrorEvenIfDividendNull => "error even for NULL",
                OnZero::Null => "NULL",
                OnZero::Zero => "zero",
            },
            "operands": operands.iter().map(shape).collect::<Vec<_>>(),
        }),
    }
}

fn constant(value: &Value) -> Json {
    match value {
        Value::Null => json!({"null": true}),
        Value::Boolean(boolean) => json!({"boolean": boolean}),
        Value::Integer(number) => json!({"integer": number.to_string()}),
        Value::Decimal(number) => {
            json!({"unscaled": number.unscaled.to_string(), "scale": number.scale})
        }
        Value::Text(text) => json!({"text": text}),
    }
}

fn decimal(kind: DecimalType) -> Json {
    json!([kind.precision, kind.scale])
}
