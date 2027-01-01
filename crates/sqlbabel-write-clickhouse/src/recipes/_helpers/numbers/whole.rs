//! `whole`: ClickHouse's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::exact::rounds_past::rounds_past;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    CastNull, DecimalType, NumberType, Operation, Operator, PastRounding, PastType, Rounding,
    WholeType,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::round::rounded;
use crate::recipes::_helpers::numbers::safe::{safe_arithmetic, safe_negate};

/// ClickHouse's own answers grow no further than this many bits.
const LARGEST_GROWN: u16 = 64;
/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 76;
/// The most bits of a whole number that ClickHouse casts to a decimal.
const LARGEST_CAST: u16 = 64;

/// The SQL for an operation on whole numbers. `None` for any other.
pub(crate) fn whole(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeAbsolute { value, result } => whole_absolute(value, result),
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Error,
        } => whole_arithmetic(operator, left, right, result),
        Operation::WholeNegate {
            value,
            result,
            past: PastType::Error,
        } => whole_negate(value, result),
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Null,
        } => safe_arithmetic(operator, left, right, result),
        Operation::WholeNegate {
            value,
            result,
            past: PastType::Null,
        } => safe_negate(value, result),
        Operation::WholeArithmetic {
            operator,
            past: PastType::Wraps,
            ..
        } => Some(own_operator(operator)),
        Operation::WholeNegate {
            past: PastType::Wraps,
            ..
        } => Some(filled("-#")),
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        } => whole_round(value, digits, rounding, result),
        Operation::WholeRound {
            digits,
            rounding,
            past: PastRounding::Wraps | PastRounding::MultipleBelow,
            ..
        } => Some(rounded(vec![Piece::Operand(0)], digits, rounding)),
        Operation::WholeToDecimal { value, result } => Some(whole_to_decimal(value, result)),
        Operation::ToDecimal {
            value,
            result,
            null,
        } => to_decimal(value, result, null),
        _ => None,
    }
}

/// An exact number as a decimal that holds it, of up to 76 digits. A cast to a type that is not `Nullable` fails on NULL, and there is none of a whole number of more than 64 bits.
fn to_decimal(value: NumberType, result: DecimalType, null: CastNull) -> Option<Vec<Piece>> {
    if result.precision > MAX_PRECISION {
        return None;
    }
    let bits = match value {
        NumberType::Whole(whole) => whole.bits,
        NumberType::Decimal(_) => 0,
    };
    match null {
        CastNull::Null => Some(number_to_decimal(bits, result)),
        CastNull::Error if bits <= LARGEST_CAST => Some(vec![
            Piece::Sql("CAST("),
            Piece::Operand(0),
            Piece::Sql(", 'Decimal("),
            Piece::Number(result.precision.into()),
            Piece::Sql(","),
            Piece::Number(result.scale.into()),
            Piece::Sql(")')"),
        ]),
        CastNull::Error | CastNull::NullOrError => None,
    }
}

/// ClickHouse's own operator wraps round to a wrong number, without an error, when its answer's type does not hold it. It is used alone only when no value can do that. Otherwise the left side is widened to a type that holds every answer, and `accurateCast` fails when the answer does not fit the wanted one. `None` when that needs more than 256 bits.
fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let exact = exact_whole(operator, left, right)?;
    let own = own_type(operator, left, right);
    if holds_whole(own, exact) {
        return if own == result {
            Some(own_operator(operator))
        } else {
            accurate_cast(own_operator(operator), result)
        };
    }
    let mut widened = vec![Piece::Sql("CAST("), Piece::Operand(0), Piece::Sql(", '")];
    widened.extend([
        Piece::Sql(name(exact)?),
        Piece::Sql("')"),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ]);
    if exact == result {
        return Some(widened);
    }
    accurate_cast(widened, result)
}

/// The operator alone, which can wrap round.
fn own_operator(operator: Operator) -> Vec<Piece> {
    vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ]
}

/// The other sign. ClickHouse gives the smallest value of a signed type back unchanged, so that type is widened first.
fn whole_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value.signed || value.bits >= LARGEST_GROWN {
        let exact = exact_whole(Operator::Subtract, value, value)?;
        let widened = vec![
            Piece::Sql("-CAST("),
            Piece::Operand(0),
            Piece::Sql(", '"),
            Piece::Sql(name(exact)?),
            Piece::Sql("')"),
        ];
        return if exact == result {
            Some(widened)
        } else {
            accurate_cast(widened, result)
        };
    }
    let plain = vec![Piece::Sql("-"), Piece::Operand(0)];
    let own = WholeType {
        bits: value.bits.saturating_mul(2),
        signed: true,
    };
    if own == result {
        Some(plain)
    } else {
        accurate_cast(plain, result)
    }
}

/// The size without its sign. ClickHouse answers in the unsigned type of the same size, which holds it. `accurateCast` fails where the wanted type is signed and does not.
fn whole_absolute(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    let plain = filled("abs(#)");
    let own = WholeType {
        bits: value.bits,
        signed: false,
    };
    if own == result {
        Some(plain)
    } else {
        accurate_cast(plain, result)
    }
}

/// Rounding to tens and up. ClickHouse keeps the type and gives a wrong number, without an error, for an answer it does not hold. Where that can happen the value is widened first, and `accurateCast` fails when the answer does not fit the wanted type.
fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let operand = vec![Piece::Operand(0)];
    if digits >= 0 {
        return if value == result {
            Some(operand)
        } else {
            accurate_cast(operand, result)
        };
    }
    if !rounds_past(value, digits, rounding) {
        let plain = rounded(operand, digits, rounding);
        return if value == result {
            Some(plain)
        } else {
            accurate_cast(plain, result)
        };
    }
    let wide = if result.bits > value.bits && holds_whole(result, value) {
        result
    } else {
        WholeType {
            bits: value.bits.saturating_mul(2),
            signed: value.signed,
        }
    };
    let widened = vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(", '"),
        Piece::Sql(name(wide)?),
        Piece::Sql("')"),
    ];
    let answer = rounded(widened, digits, rounding);
    if wide == result {
        return Some(answer);
    }
    accurate_cast(answer, result)
}

/// A whole number as an exact decimal. ClickHouse has no cast for one of more than 64 bits, but converts it itself beside a decimal, here zero. Without decimals, as every whole number is read, that fails when it does not fit.
pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Vec<Piece> {
    number_to_decimal(value.bits, result)
}

/// A whole number of this many bits, or a decimal for 0, as a decimal where NULL stays NULL.
fn number_to_decimal(bits: u16, result: DecimalType) -> Vec<Piece> {
    let mut pieces = if bits > LARGEST_CAST {
        vec![
            Piece::Operand(0),
            Piece::Sql(" + CAST(0, 'Nullable(Decimal("),
        ]
    } else {
        vec![
            Piece::Sql("CAST("),
            Piece::Operand(0),
            Piece::Sql(", 'Nullable(Decimal("),
        ]
    };
    pieces.extend([
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))')"),
    ]);
    pieces
}

/// The type ClickHouse answers in: the next size up, to 64 bits, signed when either side is and for every subtract.
fn own_type(operator: Operator, left: WholeType, right: WholeType) -> WholeType {
    let bits = left.bits.max(right.bits);
    WholeType {
        bits: if bits < LARGEST_GROWN {
            bits.saturating_mul(2)
        } else {
            bits
        },
        signed: left.signed || right.signed || operator == Operator::Subtract,
    }
}

/// `value` in `kind`, or an error when it does not fit.
pub(crate) fn accurate_cast(value: Vec<Piece>, kind: WholeType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("accurateCast(")];
    pieces.extend(value);
    pieces.extend([Piece::Sql(", '"), Piece::Sql(name(kind)?), Piece::Sql("')")]);
    Some(pieces)
}

pub(crate) fn name(kind: WholeType) -> Option<&'static str> {
    Some(match (kind.bits, kind.signed) {
        (8, true) => "Nullable(Int8)",
        (16, true) => "Nullable(Int16)",
        (32, true) => "Nullable(Int32)",
        (64, true) => "Nullable(Int64)",
        (128, true) => "Nullable(Int128)",
        (256, true) => "Nullable(Int256)",
        (8, false) => "Nullable(UInt8)",
        (16, false) => "Nullable(UInt16)",
        (32, false) => "Nullable(UInt32)",
        (64, false) => "Nullable(UInt64)",
        (128, false) => "Nullable(UInt128)",
        (256, false) => "Nullable(UInt256)",
        _ => return None,
    })
}
