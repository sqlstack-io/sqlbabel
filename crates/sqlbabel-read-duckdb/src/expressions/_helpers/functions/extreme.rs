//! `greatest` and `least`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick, WholeType,
};
use sqlbabel_tree::tree::main::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::numbers::whole::{whole_sides, written_type};
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;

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

/// Whole numbers take the smallest type that holds every side. Beside a decimal each counts as many digits as its type has. Where decimals of different types need more than 38 digits, DuckDB rounds them without an error, so that is not read. A whole number that does not fit beside one fails.
pub(crate) fn extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    if sides.iter().any(|(_, kind)| matches!(kind, Kind::Float(_))) {
        return float_extreme(pick, sides);
    }
    let decimals: Vec<NumberType> = sides
        .iter()
        .filter_map(|(_, kind)| match kind {
            Kind::Decimal(decimal) => Some(NumberType::Decimal(*decimal)),
            _ => None,
        })
        .collect();
    let whole = if decimals.is_empty() {
        let kinds = sides.iter().map(|(_, kind)| Ok(*kind));
        let shared = kinds.reduce(|held, kind| common_whole(held?, kind?));
        Some(shared.ok_or(Unread::Unsupported)??)
    } else {
        None
    };
    let beside_decimal = !decimals.is_empty();
    let counted: Vec<NumberType> = sides
        .iter()
        .filter_map(|(_, kind)| match kind {
            Kind::Decimal(decimal) => Some(NumberType::Decimal(*decimal)),
            Kind::Whole(own) => Some(NumberType::Whole(*own)),
            Kind::WholeNumber(number) => Some(NumberType::Whole(written_type(*number))),
            Kind::Float(_) | Kind::Other => None,
        })
        .collect();
    let sides = sides
        .into_iter()
        .map(|(node, kind)| match kind {
            Kind::Decimal(decimal) => Ok((node, NumberType::Decimal(decimal))),
            Kind::Whole(own) => Ok((node, NumberType::Whole(own))),
            Kind::WholeNumber(number) => {
                let own = NumberType::Whole(written_type(number));
                Ok((node, if beside_decimal { digits(number)? } else { own }))
            }
            Kind::Float(_) | Kind::Other => Err(Unread::UnsupportedTypes),
        })
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
    let result = match whole {
        Some(Kind::Whole(whole)) => NumberType::Whole(whole),
        Some(_) => return Err(Unread::UnsupportedTypes),
        None => {
            let too_long = decimals.iter().any(|kind| Some(kind) != decimals.first())
                && exact_extreme(&decimals).is_none_or(|kind| kind.precision > MAX_PRECISION);
            if too_long {
                return Err(Unread::UnsupportedTypes);
            }
            let every = exact_extreme(&counted).ok_or(Unread::UnsupportedTypes)?;
            NumberType::Decimal(DecimalType {
                precision: every.precision.min(MAX_PRECISION),
                scale: every.scale,
            })
        }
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

/// As many digits as `number` has.
fn digits(number: i64) -> Result<NumberType, Unread> {
    let precision =
        u8::try_from(number.unsigned_abs().to_string().len()).map_err(|_| Unread::Unsupported)?;
    Ok(NumberType::Decimal(DecimalType {
        precision,
        scale: 0,
    }))
}

/// The smallest type that holds two whole numbers. DuckDB has none for a signed one beside a UHUGEINT.
fn common_whole(left: Kind, right: Kind) -> Result<Kind, Unread> {
    let (left, right) = whole_sides(left, right).ok_or(Unread::UnsupportedTypes)?;
    let (wider, other) = if left.bits < right.bits {
        (right, left)
    } else {
        (left, right)
    };
    let unsigned = if left.signed { right.bits } else { left.bits };
    let kind = if left.signed == right.signed || (wider.signed && wider.bits > other.bits) {
        wider
    } else {
        WholeType {
            bits: unsigned.saturating_mul(2),
            signed: true,
        }
    };
    if kind.bits > MAX_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    Ok(Kind::Whole(kind))
}

/// NaN is the greatest number. Between 0 and -0 the 32-bit functions do not always keep the first, so they are not read.
fn float_extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let is_double = |kind: Kind| kind == Kind::Float(width);
    if !sides.iter().any(|(_, kind)| is_double(*kind)) {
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

/// `operation` on `left` and `right`. DuckDB always works out both.
fn both(operation: Operation, left: Node, right: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![left, right],
    }
}
