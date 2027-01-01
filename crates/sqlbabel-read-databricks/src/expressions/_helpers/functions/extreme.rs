//! `greatest` and `least`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick, WholeType,
};
use sqlbabel_tree::tree::main::shapes::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::numbers::whole::decimal_of_whole;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;

/// What `expression` asks for and of what, when it is one of these functions.
pub(crate) fn asked(expression: &Expression) -> Option<(Pick, &[Expression])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let pick = if is_plain(call, "greatest") {
        Pick::Greatest
    } else if is_plain(call, "least") {
        Pick::Least
    } else {
        return None;
    };
    Some((pick, call.args.as_slice()))
}

/// Whole numbers take the widest type. Beside a decimal each counts as many digits as its type has. Where all sides need more than 38 digits, Databricks rounds them without an error, so that is not read.
pub(crate) fn extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    if sides.iter().any(|(_, kind)| matches!(kind, Kind::Float(_))) {
        return float_extreme(pick, sides);
    }
    let widest = sides
        .iter()
        .map(|(_, kind)| match kind {
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => Some(whole.bits),
            _ => None,
        })
        .collect::<Option<Vec<u16>>>()
        .and_then(|bits| bits.into_iter().max());
    let counted: Vec<NumberType> = sides
        .iter()
        .filter_map(|(_, kind)| match kind {
            Kind::Decimal(decimal) => Some(*decimal),
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => decimal_of_whole(*whole),
            _ => None,
        })
        .map(NumberType::Decimal)
        .collect();
    let sides = sides
        .into_iter()
        .map(|(node, kind)| match kind {
            Kind::Decimal(decimal) => Ok((node, NumberType::Decimal(decimal))),
            Kind::WholeNumber(precision, _) if widest.is_none() => {
                let scale = 0;
                Ok((node, NumberType::Decimal(DecimalType { precision, scale })))
            }
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => {
                Ok((node, NumberType::Whole(whole)))
            }
            _ => Err(Unread::UnsupportedTypes),
        })
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
    let result = if let Some(bits) = widest {
        NumberType::Whole(WholeType { bits, signed: true })
    } else {
        let every = exact_extreme(&counted)
            .filter(|every| every.precision <= MAX_PRECISION)
            .ok_or(Unread::UnsupportedTypes)?;
        NumberType::Decimal(every)
    };
    let of = |left, right| ExtremeOf::Exact {
        left,
        right,
        result,
    };
    let node = extreme_in_order((pick, Nulls::Skipped), (sides, result), of, both)
        .ok_or(Unread::Unsupported)?;
    let kind = match result {
        NumberType::Decimal(decimal) => Kind::Decimal(decimal),
        NumberType::Whole(whole) => Kind::Whole(whole),
    };
    Ok((node, kind))
}

/// NaN is the greatest number. Only 32-bit numbers on every side give a 32-bit answer that is read.
fn float_extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    let is_single = |kind: Kind| kind == Kind::Float(FloatWidth::Single);
    let width = if sides.iter().all(|(_, kind)| is_single(*kind)) {
        FloatWidth::Single
    } else {
        FloatWidth::Double
    };
    if !sides.iter().any(|(_, kind)| *kind == Kind::Float(width)) {
        return Err(Unread::UnsupportedTypes);
    }
    let nan = match pick {
        Pick::Greatest => NanBeside::Wins,
        Pick::Least => NanBeside::Skipped,
    };
    let sides = sides
        .into_iter()
        .map(|(node, kind)| Ok((to_float(node, kind, width)?, ())))
        .collect::<Result<Vec<(Node, ())>, Unread>>()?;
    let of = |(), ()| ExtremeOf::Float { width, nan };
    let node = extreme_in_order((pick, Nulls::Skipped), (sides, ()), of, both)
        .ok_or(Unread::Unsupported)?;
    Ok((node, Kind::Float(width)))
}

/// `operation` on `left` and `right`. These functions always work out both, unlike Databricks's operators.
fn both(operation: Operation, left: Node, right: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![left, right],
    }
}
