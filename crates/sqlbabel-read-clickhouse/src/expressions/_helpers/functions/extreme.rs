//! `greatest` and `least`, and `max2` and `min2`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, NanBeside, Nulls, NumberType, Operation, Pick, WholeType,
};
use sqlbabel_tree::tree::main::shapes::extreme_in_order::extreme_in_order;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most bits of a whole number that ClickHouse compares with a decimal, or gives a signed type beside a UInt64.
const LARGEST_SMALL: u16 = 64;
/// The most bits of a whole number that ClickHouse compares with a floating-point one.
const LARGEST_BESIDE_FLOAT: u16 = 32;
/// The fewest bits ClickHouse keeps a decimal in. A signed whole number of as many bits takes the storage of its own size.
const SMALLEST_STORAGE: u16 = 32;
/// The most bits a ClickHouse whole number has.
const MAX_BITS: u16 = 256;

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

/// What `expression` asks for and of which two, when it is `max2` or `min2`.
pub(crate) fn asked_of_two(expression: &Expression) -> Option<(Pick, [&Expression; 2])> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let pick = if is_plain(call, "max2") {
        Pick::Greatest
    } else if is_plain(call, "min2") {
        Pick::Least
    } else {
        return None;
    };
    match call.args.as_slice() {
        [left, right] => Some((pick, [left, right])),
        _ => None,
    }
}

/// `max2` and `min2` turn both sides into 64-bit floating-point numbers, and give NULL beside a NULL. Of 0 and -0, and beside a NaN on either side, they give the second, so the sides change places here.
pub(crate) fn of_two(
    pick: Pick,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let is_taken = |kind: Kind| match kind {
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => whole.bits <= LARGEST_SMALL,
        _ => true,
    };
    if !is_taken(left_kind) || !is_taken(right_kind) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let operation = Operation::Extreme {
        pick,
        nulls: Nulls::NullIfAny,
        value: ExtremeOf::Float {
            width,
            nan: NanBeside::First,
        },
    };
    let node = both(
        operation,
        to_float(right, right_kind, width)?,
        to_float(left, left_kind, width)?,
    );
    Ok((node, Kind::Float(width)))
}

/// Whole numbers take the smallest type that holds every side, and decimals the largest storage with the most decimals. A side that storage does not hold fails, even when it is not the answer.
pub(crate) fn extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    if sides.iter().any(|(_, kind)| matches!(kind, Kind::Float(_))) {
        return float_extreme(pick, sides);
    }
    let kinds: Vec<NumberType> = sides
        .iter()
        .filter_map(|(_, kind)| match kind {
            Kind::Decimal(decimal) => Some(NumberType::Decimal(*decimal)),
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => Some(NumberType::Whole(*whole)),
            Kind::Float(_) | Kind::DoubleList | Kind::Other => None,
        })
        .collect();
    let result = common_type(&kinds)?;
    let sides = sides
        .into_iter()
        .map(|(node, kind)| match kind {
            Kind::Decimal(decimal) => Ok((node, NumberType::Decimal(decimal))),
            Kind::WholeNumber(precision, _) if matches!(result, NumberType::Decimal(_)) => {
                let scale = 0;
                Ok((node, NumberType::Decimal(DecimalType { precision, scale })))
            }
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => {
                Ok((node, NumberType::Whole(whole)))
            }
            Kind::Float(_) | Kind::DoubleList | Kind::Other => Err(Unread::UnsupportedTypes),
        })
        .collect::<Result<Vec<(Node, NumberType)>, Unread>>()?;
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

/// The type ClickHouse puts every side in.
fn common_type(kinds: &[NumberType]) -> Result<NumberType, Unread> {
    let first = *kinds.first().ok_or(Unread::Unsupported)?;
    if kinds.iter().all(|kind| *kind == first) {
        return Ok(first);
    }
    let scales = kinds.iter().filter_map(|kind| match kind {
        NumberType::Decimal(decimal) => Some(decimal.scale),
        NumberType::Whole(_) => None,
    });
    let Some(scale) = scales.max() else {
        return common_whole(kinds).map(NumberType::Whole);
    };
    let mut precision: u8 = 0;
    for kind in kinds {
        let digits = match kind {
            NumberType::Decimal(decimal) => decimal.precision,
            NumberType::Whole(whole) if whole.bits > LARGEST_SMALL => {
                return Err(Unread::UnsupportedTypes);
            }
            NumberType::Whole(whole) => {
                let digits = digits_of_whole(*whole).ok_or(Unread::UnsupportedTypes)?;
                let fits_storage = scale == 0 && whole.signed && whole.bits >= SMALLEST_STORAGE;
                digits
                    .saturating_sub(u8::from(fits_storage))
                    .saturating_add(scale)
            }
        };
        precision = precision.max(stored_digits(digits)?);
    }
    Ok(NumberType::Decimal(DecimalType { precision, scale }))
}

/// The smallest type that holds every one of these whole numbers. ClickHouse makes none for an Int64 or smaller beside a UInt64.
fn common_whole(kinds: &[NumberType]) -> Result<WholeType, Unread> {
    let most = |signed: bool| {
        let sizes = kinds.iter().filter_map(|kind| match kind {
            NumberType::Whole(whole) if whole.signed == signed => Some(whole.bits),
            _ => None,
        });
        sizes.max()
    };
    let kind = match (most(true), most(false)) {
        (Some(bits), None) => WholeType { bits, signed: true },
        (None, Some(bits)) => WholeType {
            bits,
            signed: false,
        },
        (Some(bits), Some(unsigned)) if bits > unsigned => WholeType { bits, signed: true },
        (Some(_), Some(unsigned)) if unsigned != LARGEST_SMALL && unsigned < MAX_BITS => {
            WholeType {
                bits: unsigned.saturating_mul(2),
                signed: true,
            }
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    Ok(kind)
}

/// Both functions skip NaN. ClickHouse compares no decimal with a floating-point number, and no whole number of 64 bits or more. Only 32-bit numbers on every side give a 32-bit answer that is read.
fn float_extreme(pick: Pick, sides: Vec<(Node, Kind)>) -> Result<(Node, Kind), Unread> {
    let is_single = |kind: Kind| kind == Kind::Float(FloatWidth::Single);
    let width = if sides.iter().all(|(_, kind)| is_single(*kind)) {
        FloatWidth::Single
    } else {
        FloatWidth::Double
    };
    let nan = NanBeside::Skipped;
    let compared = sides.iter().all(|(_, kind)| match kind {
        Kind::Float(_) => true,
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => whole.bits <= LARGEST_BESIDE_FLOAT,
        Kind::Decimal(_) | Kind::DoubleList | Kind::Other => false,
    });
    if !compared || !sides.iter().any(|(_, kind)| *kind == Kind::Float(width)) {
        return Err(Unread::UnsupportedTypes);
    }
    let sides = sides
        .into_iter()
        .map(|(node, kind)| Ok((to_float(node, kind, width)?, ())))
        .collect::<Result<Vec<(Node, ())>, Unread>>()?;
    let of = |(), ()| ExtremeOf::Float { width, nan };
    let node = extreme_in_order((pick, Nulls::Skipped), (sides, ()), of, both)
        .ok_or(Unread::Unsupported)?;
    Ok((node, Kind::Float(width)))
}

/// `operation` on `left` and `right`. ClickHouse always works out both.
fn both(operation: Operation, left: Node, right: Node) -> Node {
    Node::Operation {
        operation,
        operands: vec![left, right],
    }
}
