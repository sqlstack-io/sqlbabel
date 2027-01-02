//! `intDiv`, `%`, `modulo` and `positiveModulo`, and the names of each that never fail.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    DecimalType, NumberType, OnZero, Operation, RemainderFails, RemainderSign, WholeType,
};
use sqlbabel_tree::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::numbers::float::float_remainder;
use crate::expressions::_helpers::numbers::whole::{grown, whole_sides};
use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The bits of the largest type that stays exact when a remainder's type depends on it.
const LARGEST_EXACT: u16 = 64;
const SIGNED: Asked = Asked::Remainder(RemainderSign::Dividend);
const POSITIVE: Asked = Asked::Remainder(RemainderSign::NeverNegative);

/// Which of the two a query asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The quotient, cut to a whole number.
    WholeDivide,
    /// What is left, with this sign.
    Remainder(RemainderSign),
}

/// What one of them answers where it has nothing to divide by, or the quotient is too large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Instead {
    /// The query fails.
    Fails,
    /// NULL.
    Null,
    /// Zero.
    Zero,
}

/// The functions, and what each asks for.
const FUNCTIONS: [(&str, Asked, Instead); 14] = [
    ("intDiv", Asked::WholeDivide, Instead::Fails),
    ("intDivOrNull", Asked::WholeDivide, Instead::Null),
    ("intDivOrZero", Asked::WholeDivide, Instead::Zero),
    ("modulo", SIGNED, Instead::Fails),
    ("mod", SIGNED, Instead::Fails),
    ("moduloOrNull", SIGNED, Instead::Null),
    ("modOrNull", SIGNED, Instead::Null),
    ("moduloOrZero", SIGNED, Instead::Zero),
    ("positiveModulo", POSITIVE, Instead::Fails),
    ("positive_modulo", POSITIVE, Instead::Fails),
    ("pmod", POSITIVE, Instead::Fails),
    ("positiveModuloOrNull", POSITIVE, Instead::Null),
    ("positive_modulo_or_null", POSITIVE, Instead::Null),
    ("pmodOrNull", POSITIVE, Instead::Null),
];

/// What `expression` asks for, and its two sides.
pub(crate) fn asked(expression: &Expression) -> Option<(Asked, Instead, [&Expression; 2])> {
    if let Expression::Mod(sides) = expression {
        return Some((SIGNED, Instead::Fails, [&sides.left, &sides.right]));
    }
    let Expression::Function(call) = expression else {
        return None;
    };
    let (_, asked, instead) = FUNCTIONS
        .into_iter()
        .find(|(name, ..)| is_plain(call, name))?;
    match call.args.as_slice() {
        [left, right] => Some((asked, instead, [left, right])),
        _ => None,
    }
}

/// Between whole numbers `intDiv` answers in the dividend's size and a remainder in the divisor's. Where that makes ClickHouse answer with a wrong number, or fail depending on the rows beside it, it is not read. Nor are decimals it would divide without lining up their digits. `intDiv` first adds the divisor's decimals to both sides, which can go past their storage. `%` fails on every row where twice the decimals do not fit it. A remainder that never fails takes no decimal beside a floating-point number.
pub(crate) fn whole_divide(
    (asked, instead): (Asked, Instead),
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let kinds = [left_kind, right_kind];
    let has_float = kinds.iter().any(|kind| matches!(kind, Kind::Float(_)));
    let has_decimal = kinds.iter().any(|kind| matches!(kind, Kind::Decimal(_)));
    if has_float && has_decimal && instead != Instead::Fails {
        return Err(Unread::UnsupportedTypes);
    }
    let (instead, on_zero) = if instead != Instead::Fails && is_harmless(&right) {
        (Instead::Fails, OnZero::ErrorEvenIfDividendNull)
    } else {
        (instead, on_zero)
    };
    if let Asked::Remainder(sign) = asked
        && has_float
    {
        let on_zero = if instead == Instead::Zero {
            OnZero::Error
        } else {
            on_zero
        };
        return float_remainder((left, left_kind), (right, right_kind), sign, on_zero);
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        let is_minus_one = matches!(right, Node::Value(Value::Integer(-1)));
        let is_written = matches!(right, Node::Value(_));
        let meets_smallest = left_type.signed && right_type.signed && (!is_written || is_minus_one);
        let fails = match instead {
            Instead::Fails if meets_smallest => RemainderFails::SmallestOverMinusOne,
            Instead::Null if meets_smallest => RemainderFails::NullOnSmallestOverMinusOne,
            _ => RemainderFails::Never,
        };
        let on_zero = match (asked, instead) {
            (Asked::WholeDivide, Instead::Null) if meets_smallest => OnZero::NullOrTooLarge,
            (Asked::WholeDivide, Instead::Zero) if meets_smallest => OnZero::ZeroOrTooLarge,
            _ => on_zero,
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
    let takes_decimals =
        instead == Instead::Fails || (asked, instead) == (Asked::WholeDivide, Instead::Zero);
    if !takes_decimals {
        return Err(Unread::UnsupportedTypes);
    }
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

/// Whether nothing fails over `divisor`: a written number other than 0 and -1.
fn is_harmless(divisor: &Node) -> bool {
    is_nonzero_number(divisor) && !matches!(divisor, Node::Value(Value::Integer(-1)))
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
