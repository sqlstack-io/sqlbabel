//! `hypot` and `log1p`.

use sqlbabel_tree::operations::models::{
    FloatWidth, MathsFunction, MathsRules, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{is_long, to_float};
use crate::expressions::models::Kind;

/// They answer in 64-bit floating point, and take no whole number of more than 64 bits.
pub(crate) fn maths(
    function: MathsFunction,
    sides: Vec<(Node, Kind)>,
) -> Result<(Node, Kind), Unread> {
    if sides.iter().any(|(_, kind)| is_long(*kind)) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let rules = MathsRules {
        function,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: 1,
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
