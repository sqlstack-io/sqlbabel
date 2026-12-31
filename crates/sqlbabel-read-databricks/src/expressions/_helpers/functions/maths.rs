//! `hypot`, `log1p`, `sec` and `csc`.

use sqlbabel_tree::operations::models::{
    FloatWidth, MathsFunction, MathsRules, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point, for every number, and give infinity past its limits.
pub(crate) fn maths(
    function: MathsFunction,
    sides: Vec<(Node, Kind)>,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let rules = MathsRules {
        function,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: if matches!(function, MathsFunction::LogOfOnePlus(_)) {
            1
        } else {
            2
        },
    };
    let operands = sides
        .into_iter()
        .map(|(node, kind)| to_float(node, kind, width))
        .collect::<Result<Vec<_>, _>>()?;
    let node = Node::Operation {
        operation: Operation::Maths(rules),
        operands,
    };
    Ok((node, Kind::Float(width)))
}
