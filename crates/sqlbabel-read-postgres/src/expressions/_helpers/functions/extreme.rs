//! `GREATEST` and `LEAST`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick, WholeType,
};
use sqlbabel_tree::tree::main::shapes::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::models::Kind;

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

/// Whole numbers take the widest type. Beside a numeric every side keeps all its digits.
pub(crate) fn extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    if sides.iter().any(|(_, kind)| matches!(kind, Kind::Float(_))) {
        return float_extreme(pick, sides);
    }
    let all_whole = !sides
        .iter()
        .any(|(_, kind)| matches!(kind, Kind::Decimal(_)));
    let sides = sides
        .into_iter()
        .map(|(node, kind)| match kind {
            Kind::Decimal(decimal) => Ok((node, NumberType::Decimal(decimal))),
            Kind::WholeNumber(precision, _) if !all_whole => {
                let scale = 0;
                Ok((node, NumberType::Decimal(DecimalType { precision, scale })))
            }
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => {
                Ok((node, NumberType::Whole(whole)))
            }
            Kind::Float(_) | Kind::Other => Err(Unread::UnsupportedTypes),
        })
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
    let kinds: Vec<NumberType> = sides.iter().map(|(_, kind)| *kind).collect();
    let widest = kinds.iter().filter_map(|kind| match kind {
        NumberType::Whole(whole) => Some(whole.bits),
        NumberType::Decimal(_) => None,
    });
    let result = match widest.max() {
        Some(bits) if all_whole => NumberType::Whole(WholeType { bits, signed: true }),
        _ => NumberType::Decimal(exact_extreme(&kinds).ok_or(Unread::UnsupportedTypes)?),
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

/// `operation` on `left` and `right`. PostgreSQL always works out both.
fn both(operation: Operation, left: Node, right: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![left, right],
    }
}
