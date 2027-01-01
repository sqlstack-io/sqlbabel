//! `SEC` and `CSC`.

use sqlbabel_tree::operations::models::{
    AtZero, FloatWidth, MathsFunction, MathsRules, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point, and fail past its limits. `SAFE.CSC` is NULL there.
pub(crate) fn maths(
    function: MathsFunction,
    sides: Vec<(Node, Kind)>,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let rules = MathsRules {
        function,
        past: if function == MathsFunction::Cosecant(AtZero::Null) {
            PastFloat::NullOrZero
        } else {
            PastFloat::Error
        },
        measured_max_ulps: 2,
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
