//! Databricks's random numbers from a seed.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{Operation, SeededFunction};
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::reading::typed::is_plain;

/// The functions that take a seed.
const FUNCTIONS: [(&str, SeededFunction); 3] = [
    ("rand", SeededFunction::DatabricksRand),
    ("random", SeededFunction::DatabricksRandom),
    ("randn", SeededFunction::DatabricksRandn),
];

/// The function and its seed, when `expression` is one of them with a single argument.
pub(crate) fn asked(expression: &Expression) -> Option<(SeededFunction, &Expression)> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let (_, function) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))?;
    let [seed] = call.args.as_slice() else {
        return None;
    };
    Some((function, seed))
}

/// A random number from a seed written as a whole number that 64 bits hold. Any other seed is not read.
pub(crate) fn seeded(function: SeededFunction, seed: &Expression) -> Result<Node, Unread> {
    let (sign, literal) = match seed {
        Expression::Neg(inner) => ("-", &inner.this),
        other => ("", other),
    };
    let Expression::Literal(literal) = literal else {
        return Err(Unread::Unsupported);
    };
    let Literal::Number(text) = literal.as_ref() else {
        return Err(Unread::Unsupported);
    };
    let seed = format!("{sign}{text}")
        .parse::<i64>()
        .map_err(|_| Unread::Unsupported)?;
    Ok(Node::Operation {
        operation: Operation::SeededRandom(function),
        operands: vec![Node::Value(Value::Integer(seed))],
    })
}
