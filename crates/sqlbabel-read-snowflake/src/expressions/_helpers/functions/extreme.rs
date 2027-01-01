//! `GREATEST`, `LEAST` and the versions of them that skip NULL.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick,
};
use sqlbabel_tree::tree::main::shapes::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::hidden::between;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// Each function, which of its arguments it gives, and what it does with NULL.
const FUNCTIONS: [(&str, Pick, Nulls); 4] = [
    ("GREATEST", Pick::Greatest, Nulls::NullIfAny),
    ("LEAST", Pick::Least, Nulls::NullIfAny),
    ("GREATEST_IGNORE_NULLS", Pick::Greatest, Nulls::Skipped),
    ("LEAST_IGNORE_NULLS", Pick::Least, Nulls::Skipped),
];

/// What `expression` asks for and of what, when it is one of those functions.
pub(crate) fn asked(expression: &Expression) -> Option<((Pick, Nulls), &[Expression])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    FUNCTIONS
        .into_iter()
        .find(|(name, ..)| is_plain(call, name))
        .map(|(_, pick, nulls)| ((pick, nulls), call.args.as_slice()))
}

/// Exact sides take a type with every decimal of all of them, in at most 38 digits. It fails when that does not hold one, even one that is not the answer.
pub(crate) fn extreme(
    asked: (Pick, Nulls),
    sides: Vec<(Node, ColumnType)>,
) -> Result<(Node, ColumnType), Unread> {
    if sides
        .iter()
        .any(|(_, kind)| matches!(kind, ColumnType::Float(_)))
    {
        return float_extreme(asked, sides);
    }
    let sides = sides
        .into_iter()
        .map(|(node, kind)| match kind {
            ColumnType::Decimal(decimal) => Ok((node, NumberType::Decimal(decimal))),
            _ => Err(Unread::UnsupportedTypes),
        })
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
    let kinds: Vec<NumberType> = sides.iter().map(|(_, kind)| *kind).collect();
    let every = exact_extreme(&kinds).ok_or(Unread::UnsupportedTypes)?;
    let decimal = DecimalType {
        precision: every.precision.min(MAX_PRECISION),
        scale: every.scale,
    };
    let result = NumberType::Decimal(decimal);
    let of = |left, right| ExtremeOf::Exact {
        left,
        right,
        result,
    };
    let node = extreme_in_order(asked, (sides, result), of, joined).ok_or(Unread::Unsupported)?;
    Ok((node, ColumnType::Decimal(decimal)))
}

/// NaN is the greatest number.
fn float_extreme(
    asked: (Pick, Nulls),
    sides: Vec<(Node, ColumnType)>,
) -> Result<(Node, ColumnType), Unread> {
    let width = FloatWidth::Double;
    let nan = match asked.0 {
        Pick::Greatest => NanBeside::Wins,
        Pick::Least => NanBeside::Skipped,
    };
    let sides = sides
        .into_iter()
        .map(|(node, kind)| Ok((to_float(node, kind, width)?, ())))
        .collect::<Result<Vec<(Node, ())>, Unread>>()?;
    let of = |(), ()| ExtremeOf::Float { width, nan };
    let node = extreme_in_order(asked, (sides, ()), of, joined).ok_or(Unread::Unsupported)?;
    Ok((node, ColumnType::Float(width)))
}

/// `operation` on `left` and `right`. The functions that skip NULL always work out both sides.
fn joined(operation: Operation, left: Node, right: Node) -> Node {
    if let Operation::Extreme {
        nulls: Nulls::Skipped,
        ..
    } = operation
    {
        return Node::Operation {
            operation,
            operands: vec![left, right],
        };
    }
    between(operation, left, right)
}
