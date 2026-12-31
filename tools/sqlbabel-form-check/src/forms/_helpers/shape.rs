//! A tree as data, so what a requirement expects can be compared with it.

use serde_json::{Value as Json, json};
use sqlbabel_tree::operations::main::operation_name::operation_name;
use sqlbabel_tree::operations::models::{
    DecimalType, DivideResult, FloatOnZero, FloatSource, FloatWidth, Hides, NumberType, OnZero,
    Operation, PastFloat, PastRounding, PastType, Rounding, Steps, ToFloatRule, WholeType,
    ZeroSign,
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
            "rounding": rounding_name(rounding),
            "on_zero": match on_zero {
                OnZero::Error => "error",
                OnZero::ErrorEvenIfDividendNull => "error even for NULL",
                OnZero::Null => "NULL",
                OnZero::NullOrTooLarge => "NULL, also when too large",
                OnZero::Zero => "zero",
                OnZero::ZeroEvenIfDivisorNull => "zero even for NULL",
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
        Operation::Negate { value, past } => {
            json!({"value": decimal(value), "past": past_name(past)})
        }
        Operation::Round {
            value,
            digits,
            rounding,
            result,
        } => json!({
            "value": decimal(value),
            "digits": digits,
            "rounding": rounding_name(rounding),
            "result": decimal(result),
        }),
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
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past,
        } => json!({
            "value": whole(value),
            "digits": digits,
            "rounding": rounding_name(rounding),
            "result": whole(result),
            "past": past_rounding(past),
        }),
        Operation::WholeToDecimal { value, result } => {
            json!({"value": whole(value), "result": decimal(result)})
        }
        Operation::FloatArithmetic {
            operator: _,
            width,
            past,
        } => json!({"result": float(width), "past": past_float(past)}),
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        } => json!({
            "result": float(width),
            "on_zero": match on_zero {
                FloatOnZero::InfinityOrNan => "infinity or NaN",
                FloatOnZero::Error => "error",
                FloatOnZero::ErrorUnlessNan => "error unless NaN",
            },
            "past": past_float(past),
        }),
        Operation::FloatNegate(width) => json!({"value": float(width)}),
        Operation::FloatRound {
            width,
            rounding,
            zero,
        } => json!({
            "result": float(width),
            "rounding": rounding_name(rounding),
            "zero": match zero {
                ZeroSign::Kept => "keeps its sign",
                ZeroSign::Dropped => "has no sign",
            },
        }),
        Operation::ToFloat { value, width, rule } => json!({
            "value": match value {
                FloatSource::Exact(NumberType::Decimal(kind)) => decimal(kind),
                FloatSource::Exact(NumberType::Whole(kind)) => whole(kind),
                FloatSource::Single => float(FloatWidth::Single),
            },
            "result": float(width),
            "rule": match rule {
                ToFloatRule::Nearest => "nearest",
                ToFloatRule::DigitsThenDivide => "digits, then divide",
                ToFloatRule::LongDigitsThenDivide => "digits to 64 bits, then divide",
            },
        }),
        Operation::MayHideDivideByZero(hides) => json!({
            "hides": match hides {
                Hides::BesideZeroOrNull => "beside zero or NULL",
                Hides::AfterNull => "after NULL",
                Hides::BesideNull => "beside NULL",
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
        Value::Double(number) => json!({"double": format!("{:e}", f64::from_bits(number.bits))}),
        Value::Text(text) => json!({"text": text}),
    }
}

fn rounding_name(rounding: Rounding) -> &'static str {
    match rounding {
        Rounding::HalfAwayFromZero => "half away from zero",
        Rounding::HalfToEven => "half to even",
        Rounding::TowardZero => "toward zero",
        Rounding::Down => "down",
        Rounding::Up => "up",
    }
}

fn past_name(past: PastType) -> &'static str {
    match past {
        PastType::Error => "error",
        PastType::Wraps => "wraps",
    }
}

fn past_rounding(past: PastRounding) -> &'static str {
    match past {
        PastRounding::Error => "error",
        PastRounding::Wraps => "wraps",
        PastRounding::MultipleBelow => "multiple below",
    }
}

fn past_float(past: PastFloat) -> &'static str {
    match past {
        PastFloat::InfinityOrZero => "infinity or zero",
        PastFloat::ErrorOrZero => "error or zero",
        PastFloat::Error => "error",
    }
}

/// A floating-point type: `float32` or `float64`.
fn float(width: FloatWidth) -> Json {
    json!(match width {
        FloatWidth::Single => "float32",
        FloatWidth::Double => "float64",
    })
}

/// A whole-number type, such as `int64` or `uint8`.
fn whole(kind: WholeType) -> Json {
    let sign = if kind.signed { "" } else { "u" };
    json!(format!("{sign}int{}", kind.bits))
}

fn decimal(kind: DecimalType) -> Json {
    json!([kind.precision, kind.scale])
}
