//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    BigintEnds, DecimalType, DecimalsRule, FloatDivisor, FloatOnZero, FloatRemainderRule,
    FloatSource, FloatWidth, NumberType, OnZero, Operation, Operator, PastFloat, RemainderSign,
    Replaces, Rounding, ToFloatRule, WholeType, WorkedOut, ZeroSign,
};
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::main::shapes::float_remainder as remainder_node;
use sqlbabel_tree::tree::main::shapes::single_round_digits::single_round_digits;
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// What `floor` and `ceil` answer in.
pub(crate) const BIGINT: WholeType = WholeType {
    bits: 64,
    signed: true,
};
/// What `floor` and `ceil` with digits turn a 64-bit number into before they round it.
const DOUBLE_DECIMAL: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};
/// What they turn a 32-bit number into.
const SINGLE_DECIMAL: DecimalType = DecimalType {
    precision: 14,
    scale: 7,
};
/// The bits of an INT. No quotient of one by another whole number is near an end of a BIGINT.
const SMALL_BITS: u16 = 32;
/// The most decimals a floating-point number is rounded to here.
const MOST_FLOAT_DECIMALS: u8 = 9;

/// Whether an operation works in floating point: when either side is, and in a divide of two whole numbers. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    let whole = |kind: Kind| matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..));
    matches!(left, Kind::Float(_))
        || matches!(right, Kind::Float(_))
        || operator.is_none() && whole(left) && whole(right)
}

/// `+`, `-` or `*` in floating point. The other side becomes floating point first.
pub(crate) fn float_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(Some(operator), left_kind, right_kind);
    let past = PastFloat::InfinityOrZero;
    let node = between(
        Operation::FloatArithmetic {
            operator,
            width,
            past,
        },
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    );
    Ok((node, Kind::Float(width)))
}

/// A divide in floating point, with what the SQL around it asks for on zero. In 32 bits one that does not fail on zero is not read yet.
pub(crate) fn float_divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = width(None, left_kind, right_kind);
    let past = PastFloat::InfinityOrZero;
    let on_zero = float_on_zero(on_zero, FloatOnZero::Error);
    if width != FloatWidth::Double && on_zero != FloatOnZero::Error {
        return Err(Unread::UnsupportedTypes);
    }
    let node = between(
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        },
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    );
    Ok((node, Kind::Float(width)))
}

/// `nanvl`: the first number, or the second where the first is NaN. The second is worked out only for a row that needs it.
pub(crate) fn nanvl(
    (value, value_kind): (Node, Kind),
    (other, other_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(Some(Operator::Add), value_kind, other_kind);
    let node = Node::Operation {
        operation: Operation::FloatReplace {
            width,
            replaces: Replaces::Nan,
            worked_out: WorkedOut::WhenNeeded,
        },
        operands: vec![
            to_float(value, value_kind, width)?,
            to_float(other, other_kind, width)?,
        ],
    };
    Ok((node, Kind::Float(width)))
}

/// `%`, which is exact. Two 32-bit sides answer in 32 bits. Otherwise each side becomes a 64-bit number first. `pmod` is read between a 64-bit column and another column, or a written divisor.
pub(crate) fn float_remainder(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    sign: RemainderSign,
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = if [left_kind, right_kind] == [Kind::Float(FloatWidth::Single); 2] {
        FloatWidth::Single
    } else {
        FloatWidth::Double
    };
    let double = Kind::Float(FloatWidth::Double);
    let is_measured = match (&left, &right) {
        (Node::Column(_), Node::Column(_)) => left_kind == double || right_kind == double,
        (Node::Column(_), Node::Value(_)) => left_kind == double && is_nonzero_number(&right),
        _ => false,
    };
    let rule = match sign {
        RemainderSign::Dividend => FloatRemainderRule::Exact(width, FloatDivisor::Any),
        _ if is_measured => FloatRemainderRule::ExactPlusDivisor,
        _ => return Err(Unread::UnsupportedTypes),
    };
    let node = remainder_node::float_remainder(
        rule,
        float_on_zero(on_zero, FloatOnZero::Error),
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    )?;
    Ok((node, Kind::Float(width)))
}

/// A minus sign.
pub(crate) fn float_negate(value: Node, width: FloatWidth) -> (Node, Kind) {
    let node = Node::Operation {
        operation: Operation::FloatNegate(width),
        operands: vec![value],
    };
    (node, Kind::Float(width))
}

/// Rounding to decimals. Up to 9 decimals were measured. In 32 bits it is the exact number that is rounded.
pub(crate) fn float_round_decimals(
    value: Node,
    width: FloatWidth,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let decimals = match u8::try_from(digits) {
        Ok(decimals) if (1..=MOST_FLOAT_DECIMALS).contains(&decimals) => decimals,
        _ => return Err(Unread::UnsupportedTypes),
    };
    let rule = match width {
        FloatWidth::Double => DecimalsRule::ShortestText,
        FloatWidth::Single => DecimalsRule::Exact,
    };
    let node = Node::Operation {
        operation: Operation::FloatRoundDecimals {
            width,
            decimals,
            rounding,
            rule,
            zero: ZeroSign::Dropped,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding a 64-bit number to tens. Up to 9 digits were measured. To the nearest ten every text rounds as the exact number does.
pub(crate) fn float_round_tens(
    value: Node,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let tens = digits.unsigned_abs();
    if tens > MOST_FLOAT_DECIMALS {
        return Err(Unread::UnsupportedTypes);
    }
    let rule = if tens == 1 {
        DecimalsRule::Exact
    } else {
        DecimalsRule::AnyText
    };
    let node = Node::Operation {
        operation: Operation::FloatRoundTens {
            tens,
            rounding,
            rule,
            zero: ZeroSign::Dropped,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}

/// Rounding a 32-bit number to tens, or halves to even, as far as was measured. A zero has no sign.
pub(crate) fn single_round(
    value: Node,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    if !(1..=MOST_FLOAT_DECIMALS).contains(&digits.unsigned_abs()) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = single_round_digits(value, digits, rounding, ZeroSign::Dropped);
    Ok((node, Kind::Float(FloatWidth::Single)))
}

/// Rounding to a whole number. `round` and `bround` give a zero without a sign, and `rint` keeps it.
pub(crate) fn float_round(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Result<(Node, Kind), Unread> {
    let node = Node::Operation {
        operation: Operation::FloatRound {
            width,
            rounding,
            zero,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// `floor` and `ceil`, which answer in BIGINT. A 32-bit number becomes a 64-bit one first.
pub(crate) fn float_to_bigint(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let value = to_float(value, Kind::Float(width), FloatWidth::Double)?;
    let node = Node::Operation {
        operation: Operation::FloatToBigint {
            rounding,
            ends: bigint_ends(&value),
        },
        operands: vec![value],
    };
    Ok((node, Kind::Whole(BIGINT)))
}

/// The decimal in which `floor` and `ceil` with digits round a floating-point number: a column, or what one calculation gives in its own width. Nothing else was measured.
pub(crate) fn float_to_decimal(
    value: Node,
    width: FloatWidth,
) -> Result<(Node, DecimalType), Unread> {
    if !is_one_calculation(&value) {
        return Err(Unread::Unsupported);
    }
    let result = match width {
        FloatWidth::Single => SINGLE_DECIMAL,
        FloatWidth::Double => DOUBLE_DECIMAL,
    };
    let node = Node::Operation {
        operation: Operation::FloatToDecimal { result },
        operands: vec![value],
    };
    Ok((node, result))
}

/// Whether `node` is a column, or a minus sign, `+`, `-`, `*` or `/` with nothing but columns and written numbers in it.
fn is_one_calculation(node: &Node) -> bool {
    match node {
        Node::Column(_) => true,
        Node::Operation {
            operation:
                Operation::FloatNegate(_)
                | Operation::FloatArithmetic { .. }
                | Operation::FloatDivide {
                    on_zero: FloatOnZero::Error,
                    ..
                },
            operands,
        } => operands.iter().all(is_column_or_written),
        _ => false,
    }
}

/// Whether `node` is a column or a written number, on its own or turned into floating point.
fn is_column_or_written(node: &Node) -> bool {
    match node {
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => operands.iter().all(is_column_or_written),
        Node::Column(_) => true,
        _ => is_written_number(node),
    }
}

/// A quotient of two whole numbers stays inside a BIGINT when the first has at most 32 bits, or is signed with at most 64 and the second is written and not 0, 1 or -1. Half the largest unsigned number is already past the end as floating point.
fn bigint_ends(value: &Node) -> BigintEnds {
    let Node::Operation {
        operation,
        operands,
    } = value
    else {
        return BigintEnds::Possible;
    };
    match (operation, operands.as_slice()) {
        (Operation::MayHideFailure(_), [inner]) => bigint_ends(inner),
        (Operation::FloatDivide { .. }, [dividend, divisor]) => {
            match (whole_side(dividend), whole_side(divisor)) {
                (Some((whole, _)), Some((_, number)))
                    if whole.bits <= SMALL_BITS
                        || (whole.signed
                            && whole.bits <= BIGINT.bits
                            && matches!(number, Node::Value(Value::Integer(number)) if number.unsigned_abs() > 1)) =>
                {
                    BigintEnds::Never
                }
                _ => BigintEnds::Possible,
            }
        }
        _ => BigintEnds::Possible,
    }
}

/// A whole number used as a floating-point one, and its type.
fn whole_side(side: &Node) -> Option<(WholeType, &Node)> {
    match side {
        Node::Operation {
            operation:
                Operation::ToFloat {
                    value: FloatSource::Exact(NumberType::Whole(whole)),
                    ..
                },
            operands,
        } => operands.first().map(|number| (*whole, number)),
        _ => None,
    }
}

/// The width an operation works in: 32 bits only when both sides have them, and never in a divide.
fn width(operator: Option<Operator>, left: Kind, right: Kind) -> FloatWidth {
    if operator.is_some()
        && matches!(
            (left, right),
            (
                Kind::Float(FloatWidth::Single),
                Kind::Float(FloatWidth::Single)
            )
        )
    {
        FloatWidth::Single
    } else {
        FloatWidth::Double
    }
}

/// `node` in this width.
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(own) if own == width => return Ok(node),
        Kind::Float(_) => (FloatSource::Single, ToFloatRule::Nearest),
        Kind::Decimal(decimal) => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            ToFloatRule::Nearest,
        ),
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => (
            FloatSource::Exact(NumberType::Whole(whole)),
            ToFloatRule::Nearest,
        ),
        Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}
