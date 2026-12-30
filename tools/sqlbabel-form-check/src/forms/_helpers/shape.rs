//! A tree as data, so what a requirement expects can be compared with it.

use serde_json::{Value as Json, json};
use sqlbabel_tree::operations::main::operation_name::operation_name;
use sqlbabel_tree::operations::models::{
    DecimalType, DivideResult, Hides, OnZero, Operation, PastType, Rounding, Steps, WholeType,
};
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
            operation,
            operands,
        } => {
            let mut shown = operation_shape(*operation);
            if let Some(fields) = shown.as_object_mut() {
                fields.insert("operation".to_owned(), operation_name(*operation).into());
                fields.insert(
                    "operands".to_owned(),
                    operands.iter().map(shape).collect::<Vec<_>>().into(),
                );
            }
            shown
        }
    }
}

fn operation_shape(operation: Operation) -> Json {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result,
            rounding,
            on_zero,
        } => json!({
            "dividend": decimal(dividend),
            "divisor": decimal(divisor),
            "result": match result {
                DivideResult::Fixed(kind) => decimal(kind),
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
        }),
        Operation::Arithmetic {
            operator: _,
            left,
            right,
            result,
            steps,
        } => json!({
            "left": decimal(left),
            "right": decimal(right),
            "result": decimal(result),
            "steps": match steps {
                Steps::Exact => "exact",
                Steps::Signed128 => "signed 128-bit",
            },
        }),
        Operation::Negate(kind) => json!({"value": decimal(kind)}),
        Operation::WholeArithmetic {
            operator: _,
            left,
            right,
            result,
            past,
        } => json!({
            "left": whole(left),
            "right": whole(right),
            "result": whole(result),
            "past": past_name(past),
        }),
        Operation::WholeNegate {
            value,
            result,
            past,
        } => json!({
            "value": whole(value),
            "result": whole(result),
            "past": past_name(past),
        }),
        Operation::WholeToDecimal { value, result } => {
            json!({"value": whole(value), "result": decimal(result)})
        }
        Operation::MayHideDivideByZero(hides) => json!({
            "hides": match hides {
                Hides::BesideZeroOrNull => "beside zero or NULL",
                Hides::AfterNull => "after NULL",
            },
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

fn past_name(past: PastType) -> &'static str {
    match past {
        PastType::Error => "error",
        PastType::Wraps => "wraps",
    }
}

/// A whole-number type, such as `int64` or `uint8`.
fn whole(kind: WholeType) -> Json {
    let sign = if kind.signed { "" } else { "u" };
    json!(format!("{sign}int{}", kind.bits))
}

fn decimal(kind: DecimalType) -> Json {
    json!([kind.precision, kind.scale])
}
