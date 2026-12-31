//! `gamma` and `lgamma`.

use sqlbabel_tree::operations::models::{
    AtPole, FloatWidth, MathsFunction, MathsRules, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point, and give infinity or zero past its limits.
pub(crate) fn maths(name: &str, (value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let past = PastFloat::InfinityOrZero;
    let (function, measured_max_ulps) = match name.to_ascii_lowercase().as_str() {
        "gamma" => (MathsFunction::Gamma(AtPole::Float), 6),
        "lgamma" => (MathsFunction::LogGamma(AtPole::Float), 3),
        _ => return Err(Unread::Unsupported),
    };
    let node = Node::Operation {
        operation: Operation::Maths(MathsRules {
            function,
            past,
            measured_max_ulps,
        }),
        operands: vec![to_float(value, kind, FloatWidth::Double)?],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
