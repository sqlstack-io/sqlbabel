//! `DIV`, `%`, `mod`, `try_mod` and `pmod`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::numbers::float::float_remainder;
use crate::expressions::_helpers::numbers::whole::{decimal_of_whole, whole_sides};
use crate::expressions::_helpers::operators::divide::decimal;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The fewest bits `pmod` adds two whole numbers in.
const SUM_BITS: u16 = 32;
/// What `DIV` answers in.
const BIGINT: WholeType = WholeType {
    bits: 64,
    signed: true,
};

/// Which of the two a query asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The quotient, cut to a whole number.
    WholeDivide,
    /// What is left, with this sign.
    Remainder(RemainderSign),
}

/// What `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(Asked, &Expression, &Expression)> {
    let (asked, arguments) = match expression {
        Expression::Mod(sides) => {
            return Some((
                Asked::Remainder(RemainderSign::Dividend),
                &sides.left,
                &sides.right,
            ));
        }
        Expression::Function(call) if is_plain(call, "div") => {
            (Asked::WholeDivide, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "mod") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "try_mod") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "pmod") => (
            Asked::Remainder(RemainderSign::NegativeWhenBothAre),
            call.args.as_slice(),
        ),
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// `own`, or NULL for `try_mod`.
pub(crate) fn on_zero(expression: &Expression, own: OnZero) -> OnZero {
    match expression {
        Expression::Function(call) if is_plain(call, "try_mod") => OnZero::Null,
        _ => own,
    }
}

/// `DIV` always answers in a BIGINT. A remainder is in the wider of two whole-number types, or in a decimal with the fewer digits before the point and the more decimals. `pmod` adds the divisor in that type, so it is not read where the divisor may not fit. Databricks compares a DECIMAL(38,38) with 0 in fewer decimals, so a divide that is safe on zero is not read with such a divisor.
pub(crate) fn whole_divide(
    asked: Asked,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let has_float = [left_kind, right_kind]
        .iter()
        .any(|kind| matches!(kind, Kind::Float(_)));
    if let Asked::Remainder(sign) = asked
        && has_float
    {
        return float_remainder((left, left_kind), (right, right_kind), sign, on_zero);
    }
    let (dividend, divisor) = if let Some((left, right)) = whole_sides(left_kind, right_kind) {
        (NumberType::Whole(left), NumberType::Whole(right))
    } else {
        (
            number(left_kind, right_kind).ok_or(Unread::UnsupportedTypes)?,
            number(right_kind, left_kind).ok_or(Unread::UnsupportedTypes)?,
        )
    };
    if on_zero != OnZero::Error
        && matches!(divisor, NumberType::Decimal(kind) if kind.scale == MAX_PRECISION)
    {
        return Err(Unread::UnsupportedTypes);
    }
    let result = match (asked, dividend, divisor) {
        (Asked::WholeDivide, ..) => NumberType::Whole(BIGINT),
        (_, NumberType::Whole(left), NumberType::Whole(right)) => {
            NumberType::Whole(if left.bits < right.bits { right } else { left })
        }
        (Asked::Remainder(sign), ..) => decimal_remainder(dividend, divisor, sign)?,
    };
    let asked = match (asked, result) {
        (Asked::Remainder(RemainderSign::NegativeWhenBothAre), NumberType::Whole(wider))
            if can_wrap(wider, &right) =>
        {
            Asked::Remainder(RemainderSign::NegativeWhenBothAreOrWraps)
        }
        _ => asked,
    };
    let operation = match asked {
        Asked::WholeDivide => Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero,
        },
        Asked::Remainder(sign) => Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero,
            fails: RemainderFails::Never,
        },
    };
    let kind = match result {
        NumberType::Decimal(kind) => Kind::Decimal(kind),
        NumberType::Whole(kind) => Kind::Whole(kind),
    };
    Ok((between(operation, left, right), kind))
}

/// Whether adding `divisor` to a negative remainder, which is smaller than it, can pass the end of `wider`. Smaller numbers than an INT are added as one, so those never do.
fn can_wrap(wider: WholeType, divisor: &Node) -> bool {
    let quarter = 1_i128 << wider.bits.saturating_sub(2).min(126);
    let is_near =
        matches!(divisor, Node::Value(Value::Integer(number)) if i128::from(*number) >= -quarter);
    wider.bits >= SUM_BITS && !is_near
}

fn decimal_remainder(
    dividend: NumberType,
    divisor: NumberType,
    sign: RemainderSign,
) -> Result<NumberType, Unread> {
    let taken_as = |side| match side {
        NumberType::Decimal(decimal) => Some(decimal),
        NumberType::Whole(whole) => decimal_of_whole(whole),
    };
    let (Some(left), Some(right)) = (taken_as(dividend), taken_as(divisor)) else {
        return Err(Unread::UnsupportedTypes);
    };
    let whole = |side: DecimalType| side.precision.saturating_sub(side.scale);
    if sign != RemainderSign::Dividend && whole(right) > whole(left) {
        return Err(Unread::UnsupportedTypes);
    }
    let scale = left.scale.max(right.scale);
    let precision = whole(left)
        .min(whole(right))
        .saturating_add(scale)
        .clamp(1, MAX_PRECISION);
    Ok(NumberType::Decimal(DecimalType { precision, scale }))
}

/// The type `kind` is divided as beside `other`, one of which is a decimal.
fn number(kind: Kind, other: Kind) -> Option<NumberType> {
    match (kind, other) {
        (Kind::Whole(whole), Kind::Decimal(_)) => Some(NumberType::Whole(whole)),
        _ => decimal(kind, other).map(NumberType::Decimal),
    }
}
