//! `whole`: DuckDB's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, Rounding, WholeType};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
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

/// DuckDB answers in the wider side's type and fails past it. The left side is widened first when the answer needs more, and the answer is put in the wanted type, which fails when it does not fit. `None` when no DuckDB type holds every step.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let plain = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    let own = own_type(left, right);
    if own == Some(result) {
        return Some(plain);
    }
    let exact = exact_whole(operator, left, right)?;
    if own.is_some_and(|own| holds_whole(own, exact)) {
        return cast(plain, result);
    }
    let mut widened = cast(vec![Piece::Operand(0)], exact)?;
    widened.extend([Piece::Sql(operator_sql(operator)), Piece::Operand(1)]);
    if exact == result {
        return Some(widened);
    }
    cast(widened, result)
}

/// The other sign, in the wanted type. DuckDB keeps the type and fails past it. The largest unsigned numbers fit a signed type of the same size only once they are below zero, so they are widened first. `None` when no DuckDB type does.
pub(crate) fn whole_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result {
        return Some(vec![Piece::Sql("-"), Piece::Operand(0)]);
    }
    let wide = if holds_whole(result, value) {
        result
    } else {
        exact_whole(Operator::Subtract, value, value)?
    };
    let mut pieces = vec![Piece::Sql("-")];
    pieces.extend(cast(vec![Piece::Operand(0)], wide)?);
    if wide == result {
        return Some(pieces);
    }
    cast(pieces, result)
}

/// The size without its sign, in the wanted type. DuckDB keeps the type and fails past it. An unsigned type does not hold the value itself, so that is widened first. `None` when no DuckDB type does.
pub(crate) fn whole_absolute(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result {
        return Some(filled("abs(#)"));
    }
    let wide = if holds_whole(result, value) {
        result
    } else {
        exact_whole(Operator::Subtract, value, value)?
    };
    let mut pieces = vec![Piece::Sql("abs(")];
    pieces.extend(cast(vec![Piece::Operand(0)], wide)?);
    pieces.push(Piece::Sql(")"));
    if wide == result {
        return Some(pieces);
    }
    cast(pieces, result)
}

/// Rounding to tens and up. `round` and `round_even` keep a signed type and fail past it, and give an unsigned number a BIGINT, or a HUGEINT for a UBIGINT, but a UHUGEINT floating point. `floor` and `ceil` always give floating point, so those start from the cut-off number.
pub(crate) fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let is_half = matches!(rounding, Rounding::HalfAwayFromZero | Rounding::HalfToEven);
    let own = match (is_half && digits < 0 && !value.signed, value.bits) {
        (true, MAX_BITS) => return None,
        (true, _) => signed_answer(value.bits),
        (false, _) if holds_whole(result, value) => result,
        (false, _) => value,
    };
    let own = if own == UBIGINT && digits == MISCUT_DIGITS {
        WholeType {
            bits: MAX_BITS,
            signed: false,
        }
    } else {
        own
    };
    let operand = if own == value || (is_half && digits < 0 && !value.signed) {
        vec![Piece::Operand(0)]
    } else {
        cast(vec![Piece::Operand(0)], own)?
    };
    let answer = match rounding {
        _ if digits >= 0 => operand,
        Rounding::HalfAwayFromZero => called("round(", operand, digits),
        Rounding::HalfToEven => called("round_even(", operand, digits),
        Rounding::TowardZero => called("trunc(", operand, digits),
        Rounding::Down => moved(operand, digits, own, [" - ", "< "])?,
        Rounding::Up => moved(operand, digits, own, [" + ", "> "])?,
    };
    if own == result {
        return Some(answer);
    }
    cast(answer, result)
}

/// `operand` cut off, and one step further where that went the wrong way.
fn moved(
    operand: Vec<Piece>,
    digits: i8,
    kind: WholeType,
    [sign, compare]: [&'static str; 2],
) -> Option<Vec<Piece>> {
    let cut = || called("trunc(", vec![Piece::Sql("v")], digits);
    let mut pieces = vec![Piece::Sql("list_transform([")];
    pieces.extend(operand);
    pieces.push(Piece::Sql("], lambda v: "));
    pieces.extend(cut());
    pieces.extend([
        Piece::Sql(sign),
        Piece::Sql("CASE WHEN v "),
        Piece::Sql(compare),
    ]);
    pieces.extend(cut());
    pieces.push(Piece::Sql(" THEN "));
    pieces.extend(cast(step_sql(1, digits)?, kind)?);
    pieces.push(Piece::Sql(" ELSE 0 END)[1]"));
    Some(pieces)
}

fn called(function: &'static str, value: Vec<Piece>, digits: i8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(")"));
    pieces
}

/// An exact number as a decimal that holds it. No decimal here has more than 38 digits, so a longer type is refused.
pub(crate) fn to_decimal(value: NumberType, result: DecimalType) -> Option<Vec<Piece>> {
    if result.precision > MAX_PRECISION {
        return None;
    }
    Some(if value == NumberType::Decimal(result) {
        vec![Piece::Operand(0)]
    } else {
        whole_to_decimal(result)
    })
}

/// A whole number as an exact decimal.
pub(crate) fn whole_to_decimal(result: DecimalType) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ]
}

/// The type DuckDB answers in: the wider side's. A signed side no wider than an unsigned one makes a BIGINT, or a HUGEINT beside a UBIGINT. `None` where that is floating point.
pub(crate) fn own_type(left: WholeType, right: WholeType) -> Option<WholeType> {
    if left.signed == right.signed {
        return Some(WholeType {
            bits: left.bits.max(right.bits),
            signed: left.signed,
        });
    }
    let (signed, unsigned) = if left.signed {
        (left, right)
    } else {
        (right, left)
    };
    if signed.bits > unsigned.bits {
        return Some(signed);
    }
    Some(signed_answer(unsigned.bits)).filter(|kind| kind.bits <= MAX_BITS)
}

/// The signed type DuckDB makes of an unsigned number of this many bits: a BIGINT, or twice the size when that is more.
fn signed_answer(bits: u16) -> WholeType {
    WholeType {
        bits: bits.saturating_mul(2).max(BIGINT_BITS),
        signed: true,
    }
}

pub(crate) fn cast(value: Vec<Piece>, kind: WholeType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.push(Piece::Sql(match (kind.bits, kind.signed) {
        (8, true) => " AS TINYINT)",
        (16, true) => " AS SMALLINT)",
        (32, true) => " AS INTEGER)",
        (64, true) => " AS BIGINT)",
        (128, true) => " AS HUGEINT)",
        (8, false) => " AS UTINYINT)",
        (16, false) => " AS USMALLINT)",
        (32, false) => " AS UINTEGER)",
        (64, false) => " AS UBIGINT)",
        (128, false) => " AS UHUGEINT)",
        _ => return None,
    }));
    Some(pieces)
}
