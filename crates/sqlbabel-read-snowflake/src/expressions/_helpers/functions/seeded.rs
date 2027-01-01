//! Snowflake's random numbers from a seed.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{Operation, SeededFunction};
use sqlbabel_tree::tree::models::{Node, Value};

use crate::expressions::_helpers::functions::round::is_plain;

/// A random number from a seed written as a whole number that 64 bits hold. Any other seed is not read.
pub(crate) fn seeded(expression: &Expression) -> Option<Node> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let function = is_plain(call, "RANDOM").then_some(SeededFunction::SnowflakeRandom)?;
    let [seed] = call.args.as_slice() else {
        return None;
    };
    Some(Node::Operation {
        operation: Operation::SeededRandom(function),
        operands: vec![Node::Value(Value::Integer(written_seed(seed)?))],
    })
}

fn written_seed(seed: &Expression) -> Option<i64> {
    let (sign, literal) = match seed {
        Expression::Neg(inner) => ("-", &inner.this),
        other => ("", other),
    };
    let Expression::Literal(literal) = literal else {
        return None;
    };
    let Literal::Number(text) = literal.as_ref() else {
        return None;
    };
    let is_digits = text.bytes().all(|byte| byte.is_ascii_digit());
    is_digits
        .then(|| format!("{sign}{text}").parse::<i64>().ok())
        .flatten()
}
