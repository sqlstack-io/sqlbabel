//! `intDiv`, `%`, `modulo` and `positiveModulo`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign, WholeType,
};
use sqlbabel_tree::tree::main::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::numbers::float::float_remainder;
use crate::expressions::_helpers::numbers::whole::{grown, whole_sides};
use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The bits of the largest type that stays exact when a remainder's type depends on it.
const LARGEST_EXACT: u16 = 64;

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
        Expression::Function(call) if is_plain(call, "intDiv") => {
            (Asked::WholeDivide, call.args.as_slice())
        }
        Expression::Function(call) if is_plain(call, "modulo") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "mod") => (
            Asked::Remainder(RemainderSign::Dividend),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "positiveModulo") => (
            Asked::Remainder(RemainderSign::NeverNegative),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "positive_modulo") => (
            Asked::Remainder(RemainderSign::NeverNegative),
            call.args.as_slice(),
        ),
        Expression::Function(call) if is_plain(call, "pmod") => (
            Asked::Remainder(RemainderSign::NeverNegative),
            call.args.as_slice(),
        ),
        _ => return None,
    };
    match arguments {
        [left, right] => Some((asked, left, right)),
        _ => None,
    }
}

/// Between whole numbers `intDiv` answers in the dividend's size and a remainder in the divisor's. Where that makes ClickHouse answer with a wrong number, or fail depending on the rows beside it, it is not read. Nor are decimals it would divide without lining up their digits. `intDiv` first adds the divisor's decimals to both sides, which can go past their storage. `%` fails on every row where twice the decimals do not fit it.
pub(crate) fn whole_divide(
    asked: Asked,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let has_float = [left_kind, right_kind]
        .iter()
        .any(|kind| matches!(kind, Kind::Float(_)));
    if has_float && asked == Asked::Remainder(RemainderSign::Dividend) {
        return float_remainder((left, left_kind), (right, right_kind), on_zero);
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        let is_minus_one = matches!(right, Node::Value(Value::Integer(-1)));
        let is_written = matches!(right, Node::Value(_));
        let fails = if left_type.signed && right_type.signed && !is_written {
            RemainderFails::SmallestOverMinusOne
        } else {
            RemainderFails::Never
        };
        let result = match asked {
            Asked::WholeDivide => quotient(left_type, right_type),
            Asked::Remainder(RemainderSign::Dividend)
                if is_minus_one
                    || (left_type.signed
                        && right_type.signed
                        && matches!(left, Node::Value(_))) =>
            {
                None
            }
            Asked::Remainder(RemainderSign::Dividend) => rest(left_type, right_type),
            Asked::Remainder(_) => (!left_type.signed || !right_type.signed).then_some(WholeType {
                bits: right_type.bits,
                signed: false,
            }),
        }
        .ok_or(Unread::UnsupportedTypes)?;
        let operation = operation(
            asked,
            [left_type, right_type, result].map(NumberType::Whole),
            on_zero,
            fails,
        );
        return Ok((node(operation, left, right)?, Kind::Whole(result)));
    }
    let (Kind::Decimal(dividend), Kind::Decimal(divisor)) = (left_kind, right_kind) else {
        return Err(Unread::UnsupportedTypes);
    };
    let stored = stored_digits(dividend.precision.max(divisor.precision))?;
    let fits = |digits: u8| digits.saturating_add(divisor.scale) <= stored;
    let is_exact = match asked {
        Asked::WholeDivide => {
            divisor.scale <= dividend.scale && fits(dividend.precision) && fits(divisor.precision)
        }
        Asked::Remainder(_) => divisor.scale == dividend.scale && fits(divisor.scale),
    };
    let is_calculated = [&left, &right]
        .iter()
        .any(|side| matches!(side, Node::Operation { .. }));
    if !is_exact || is_calculated {
        return Err(Unread::UnsupportedTypes);
    }
    let (result, kind) = if asked == Asked::WholeDivide {
        let whole = WholeType {
            bits: stored_bits(stored),
            signed: true,
        };
        (NumberType::Whole(whole), Kind::Whole(whole))
    } else {
        let decimal = DecimalType {
            precision: stored,
            scale: dividend.scale,
        };
        (NumberType::Decimal(decimal), Kind::Decimal(decimal))
    };
    let operation = operation(
        asked,
        [
            NumberType::Decimal(dividend),
            NumberType::Decimal(divisor),
            result,
        ],
        on_zero,
        RemainderFails::Never,
    );
    Ok((node(operation, left, right)?, kind))
}

/// `intDiv`'s type: the dividend's size, signed when either side is. A signed number over an unsigned one of the same size or more is wrong for large divisors, and an unsigned one over a signed one for large dividends.
fn quotient(dividend: WholeType, divisor: WholeType) -> Option<WholeType> {
    let is_exact =
        dividend.signed == divisor.signed || (dividend.signed && divisor.bits < dividend.bits);
    is_exact.then_some(dividend)
}

/// The type of `%`: the divisor's size, or the next one up when the dividend is signed. A signed dividend of more than 64 bits wraps round beside a large unsigned divisor.
fn rest(dividend: WholeType, divisor: WholeType) -> Option<WholeType> {
    let wraps = dividend.signed
        && !divisor.signed
        && dividend.bits > divisor.bits
        && divisor.bits >= LARGEST_EXACT;
    if wraps {
        return None;
    }
    Some(WholeType {
        bits: if dividend.signed {
            grown(divisor.bits)
        } else {
            divisor.bits
        },
        signed: dividend.signed,
    })
}

/// The bits of the storage for this many digits.
fn stored_bits(digits: u8) -> u16 {
    match digits {
        9 => 32,
        18 => 64,
        _ => 128,
    }
}

fn operation(
    asked: Asked,
    [dividend, divisor, result]: [NumberType; 3],
    on_zero: OnZero,
    fails: RemainderFails,
) -> Operation {
    match asked {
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
            fails,
        },
    }
}

/// The node, or a refusal when a side can fail itself: whether that goes unnoticed here was not measured.
pub(crate) fn node(operation: Operation, left: Node, right: Node) -> Result<Node, Unread> {
    if can_fail_unnoticed(&left) || can_fail_unnoticed(&right) {
        return Err(Unread::Unsupported);
    }
    Ok(Node::Operation {
        operation,
        operands: vec![left, right],
    })
}
