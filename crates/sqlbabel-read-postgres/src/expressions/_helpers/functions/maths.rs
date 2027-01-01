//! `gamma`, `lgamma`, `erf` and `erfc`.

use sqlbabel_tree::operations::models::{
    AtPole, FloatWidth, MathsFunction, MathsRules, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point. `gamma` and `lgamma` fail past its limits, and `erfc` gives zero there.
pub(crate) fn maths(name: &str, (value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    let (function, past, measured_max_ulps) = match name.to_ascii_lowercase().as_str() {
        "gamma" => (MathsFunction::Gamma(AtPole::Error), PastFloat::Error, 9),
        "lgamma" => (MathsFunction::LogGamma(AtPole::Error), PastFloat::Error, 3),
        "erf" => (MathsFunction::ErrorFunction, PastFloat::InfinityOrZero, 1),
        "erfc" => (
            MathsFunction::ErrorFunctionRest,
            PastFloat::InfinityOrZero,
            3,
        ),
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
