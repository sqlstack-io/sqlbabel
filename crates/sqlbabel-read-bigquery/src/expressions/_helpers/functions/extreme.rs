//! `GREATEST` and `LEAST`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Pick, WholeType,
};
use sqlbabel_tree::tree::main::shapes::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::arithmetic::BIGNUMERIC;
use crate::expressions::_helpers::operators::divide::{NUMERIC, decimal, is_numeric};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// BigQuery's only whole-number type.
const INT64: WholeType = WholeType {
    bits: 64,
    signed: true,
};

/// What `expression` asks for and of what, when it is one of these functions.
pub(crate) fn asked(expression: &Expression) -> Option<(Pick, &[Expression])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let pick = if is_plain(call, "GREATEST") {
        Pick::Greatest
    } else if is_plain(call, "LEAST") {
        Pick::Least
    } else {
        return None;
    };
    Some((pick, call.args.as_slice()))
}

/// Whole numbers alone answer in INT64. The answer is a NUMERIC when every exact side is one, and a BIGNUMERIC otherwise. A number written with a point is exact only beside one of those.
pub(crate) fn extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    let exact = sides.iter().find_map(|(_, kind)| match kind {
        Kind::Decimal(_) => Some(*kind),
        _ => None,
    });
    let whole = |kind: &Kind| matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..));
    let floats = sides.iter().any(|(_, kind)| matches!(kind, Kind::Float(_)));
    if floats || (exact.is_none() && !sides.iter().all(|(_, kind)| whole(kind))) {
        return float_extreme(pick, sides);
    }
    let sides = sides
        .into_iter()
        .map(|(node, kind)| Ok((node, exact_type(kind, exact)?)))
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
    let numeric = sides.iter().all(|(_, kind)| match kind {
        NumberType::Decimal(decimal) => is_numeric(*decimal),
        NumberType::Whole(_) => true,
    });
    let result = match (exact, numeric) {
        (None, _) => NumberType::Whole(INT64),
        (Some(_), true) => NumberType::Decimal(NUMERIC),
        (Some(_), false) => NumberType::Decimal(BIGNUMERIC),
    };
    let of = |left, right| ExtremeOf::Exact {
        left,
        right,
        result,
    };
    let node = extreme_in_order((pick, Nulls::NullIfAny), (sides, result), of, between)
        .ok_or(Unread::Unsupported)?;
    let kind = match result {
        NumberType::Decimal(decimal) => Kind::Decimal(decimal),
        NumberType::Whole(whole) => Kind::Whole(whole),
    };
    Ok((node, kind))
}

/// The type of an exact side, beside the decimal `exact` if there is one.
fn exact_type(kind: Kind, exact: Option<Kind>) -> Result<NumberType, Unread> {
    match (kind, exact) {
        (Kind::Whole(whole), _) | (Kind::WholeNumber(_, whole), None) => {
            Ok(NumberType::Whole(whole))
        }
        (_, Some(exact)) => decimal(kind, exact)
            .map(NumberType::Decimal)
            .ok_or(Unread::UnsupportedTypes),
        _ => Err(Unread::UnsupportedTypes),
    }
}

/// Both functions give NaN when a side is NaN.
fn float_extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let nan = NanBeside::Wins;
    let sides = sides
        .into_iter()
        .map(|(node, kind)| Ok((to_float(node, kind, width)?, ())))
        .collect::<Result<Vec<(Node, ())>, Unread>>()?;
    let of = |(), ()| ExtremeOf::Float { width, nan };
    let node = extreme_in_order((pick, Nulls::NullIfAny), (sides, ()), of, between)
        .ok_or(Unread::Unsupported)?;
    Ok((node, Kind::Float(width)))
}
