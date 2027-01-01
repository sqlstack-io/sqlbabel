//! Whole numbers: alone, and beside a decimal.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::models::{
    DecimalType, Operation, Operator, PastRounding, PastType, Rounding, WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;
/// The bits of a BIGINT.
const BIGINT_BITS: u16 = 64;
/// The type `trunc` gets wrong.
const UBIGINT: WholeType = WholeType {
    bits: 64,
    signed: false,
};
/// `trunc` gives 0 for every UBIGINT cut to this, though 10000000000000000000 is one.
const MISCUT_DIGITS: i8 = -19;
/// Digits an INTEGER counts as beside a decimal.
const INTEGER_DIGITS: u8 = 10;
/// Digits a BIGINT counts as beside a decimal.
const BIGINT_DIGITS: u8 = 19;
/// Digits a UBIGINT counts as beside a decimal.
const UBIGINT_DIGITS: u8 = 20;

/// `+`, `-` or `*` of two whole numbers, which fails past the answer's type. A signed side no wider than an unsigned one makes a BIGINT, or a HUGEINT beside a UBIGINT; where that is floating point it is not read.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    (left, left_type): (Node, WholeType),
    (right, right_type): (Node, WholeType),
) -> Result<(Node, Kind), Unread> {
    let result = common_type(left_type, right_type)?;
    let node = between(
        Operation::WholeArithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            past: PastType::Error,
        },
        left,
        right,
    );
    Ok((node, Kind::Whole(result)))
}

/// The type DuckDB works two whole numbers out in.
pub(crate) fn common_type(left: WholeType, right: WholeType) -> Result<WholeType, Unread> {
    let result = match (left.signed, right.signed) {
        (true, false) => signed_beside_unsigned(left, right),
        (false, true) => signed_beside_unsigned(right, left),
        _ if left.bits < right.bits => right,
        _ => left,
    };
    if result.bits > MAX_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    Ok(result)
}

fn signed_beside_unsigned(signed: WholeType, unsigned: WholeType) -> WholeType {
    if signed.bits > unsigned.bits {
        return signed;
    }
    signed_answer(unsigned.bits)
}

/// The signed type DuckDB makes of an unsigned number of this many bits: a BIGINT, or twice the size when that is more.
fn signed_answer(bits: u16) -> WholeType {
    WholeType {
        bits: bits.saturating_mul(2).max(BIGINT_BITS),
        signed: true,
    }
}

/// A minus sign, which keeps the type and fails past it.
pub(crate) fn whole_negate(value: Node, kind: WholeType) -> (Node, Kind) {
    let node = Node::Operation {
        operation: Operation::WholeNegate {
            value: kind,
            result: kind,
            past: PastType::Error,
        },
        operands: vec![value],
    };
    (node, Kind::Whole(kind))
}

/// Rounding, which fails past the answer's type. `trunc` keeps the type, and so do `round` and `round_even` when it is signed. An unsigned number becomes a BIGINT there, or a HUGEINT when it was a UBIGINT. A UHUGEINT becomes floating point, and so does everything in `floor` and `ceil`, which is not read yet. Nor are more zeros than the type can round to, nor the one `trunc` DuckDB gets wrong.
pub(crate) fn whole_round(
    node: Node,
    value: WholeType,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let result = match rounding {
        Rounding::TowardZero => value,
        Rounding::HalfAwayFromZero | Rounding::HalfToEven if value.signed => value,
        Rounding::HalfAwayFromZero | Rounding::HalfToEven => signed_answer(value.bits),
        Rounding::Down | Rounding::Up => return Err(Unread::UnsupportedTypes),
    };
    let most = digits_of_whole(value).ok_or(Unread::UnsupportedTypes)?;
    if result.bits > MAX_BITS {
        return Err(Unread::UnsupportedTypes);
    }
    let miscut = rounding == Rounding::TowardZero && value == UBIGINT && digits == MISCUT_DIGITS;
    if miscut || (digits < 0 && digits.unsigned_abs() >= most) {
        return Err(Unread::Unsupported);
    }
    let node = Node::Operation {
        operation: Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Whole(result)))
}

/// The two types when both sides are whole numbers and one is a column or an answer.
pub(crate) fn whole_sides(left: Kind, right: Kind) -> Option<(WholeType, WholeType)> {
    match (left, right) {
        (Kind::Whole(left), Kind::Whole(right)) => Some((left, right)),
        (Kind::Whole(left), Kind::WholeNumber(number)) => Some((left, beside(number, left))),
        (Kind::WholeNumber(number), Kind::Whole(right)) => Some((beside(number, right), right)),
        _ => None,
    }
}

/// `value` as a decimal, which is how it is used beside one.
pub(crate) fn as_decimal((node, kind): (Node, Kind)) -> Result<(Node, DecimalType), Unread> {
    match kind {
        Kind::Decimal(decimal) => Ok((node, decimal)),
        Kind::WholeNumber(number) => {
            let precision = if is_integer(number) {
                INTEGER_DIGITS
            } else {
                BIGINT_DIGITS
            };
            Ok((node, whole_digits(precision)))
        }
        Kind::Whole(value) => {
            let result = whole_digits(match (value.bits, value.signed) {
                (8, _) => 3,
                (16, _) => 5,
                (32, _) => INTEGER_DIGITS,
                (64, true) => BIGINT_DIGITS,
                (64, false) => UBIGINT_DIGITS,
                _ => return Err(Unread::UnsupportedTypes),
            });
            let node = Node::Operation {
                operation: Operation::WholeToDecimal { value, result },
                operands: vec![node],
            };
            Ok((node, result))
        }
        Kind::Float(_) | Kind::DoubleList | Kind::Other => Err(Unread::UnsupportedTypes),
    }
}

/// A number written in the query takes the other side's type when that holds it, and is otherwise an INTEGER or a BIGINT.
fn beside(number: i64, other: WholeType) -> WholeType {
    let used = i64::BITS
        - if number < 0 {
            number.leading_ones()
        } else {
            number.leading_zeros()
        };
    let fits =
        (other.signed || number >= 0) && used + u32::from(other.signed) <= u32::from(other.bits);
    if fits {
        return other;
    }
    written_type(number)
}

/// The type of a whole number written in the query, on its own.
pub(crate) fn written_type(number: i64) -> WholeType {
    WholeType {
        bits: if is_integer(number) { 32 } else { 64 },
        signed: true,
    }
}

/// Whether DuckDB takes `number` for an INTEGER on its own. It picks the type before the minus sign, so `-2147483648` is a BIGINT.
fn is_integer(number: i64) -> bool {
    number.unsigned_abs() <= u64::from(i32::MAX.unsigned_abs())
}

fn whole_digits(precision: u8) -> DecimalType {
    DecimalType {
        precision,
        scale: 0,
    }
}
