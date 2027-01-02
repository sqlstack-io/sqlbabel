//! `float`: ClickHouse's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::sql::null_past_float::null_past_float;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal has when both ways of rounding it always agree: its digits and its power of ten are then exact in 64 bits.
const AGREED_PRECISION: u8 = 15;
/// The most digits that always fit in 64 bits, where ClickHouse rounds them only once.
const ONCE_ROUNDED_PRECISION: u8 = 19;
/// The most bits of a whole number that ClickHouse rounds only once.
const ONCE_ROUNDED_BITS: u16 = 64;

/// What is written around a number to ask whether it is infinite.
const INFINITE: [&str; 2] = ["isInfinite(", ")"];
/// What is written around a number to ask whether it is not infinite or NaN.
const FINITE: [&str; 2] = ["isFinite(", ")"];

/// `+`, `-` or `*`, which always answers in 64 bits. Rounding that to 32 bits gives what working in 32 bits does.
pub(crate) fn float_arithmetic(
    operator: Operator,
    width: FloatWidth,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if width == FloatWidth::Double && past == PastFloat::NullOrZero {
        return Some(null_past_float(
            &[
                Piece::Operand(0),
                Piece::Sql(operator_sql(operator)),
                Piece::Operand(1),
            ],
            INFINITE,
            FINITE,
        ));
    }
    if past != PastFloat::InfinityOrZero {
        return None;
    }
    if width == FloatWidth::Single {
        return Some(vec![
            Piece::Sql("toFloat32("),
            Piece::Operand(0),
            Piece::Sql(operator_sql(operator)),
            Piece::Operand(1),
            Piece::Sql(")"),
        ]);
    }
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/`, which never fails and always answers in 64 bits. The whole test for an error is inside `throwIf`: in a divide inside another, ClickHouse can run it on rows an `if` around it leaves out.
pub(crate) fn float_divide(
    width: FloatWidth,
    on_zero: FloatOnZero,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if width == FloatWidth::Double && past == PastFloat::NullOrZero && on_zero == FloatOnZero::Null
    {
        return Some(null_past_float(
            &[
                Piece::Operand(0),
                Piece::Sql(" / NULLIF("),
                Piece::Operand(1),
                Piece::Sql(", 0)"),
            ],
            INFINITE,
            FINITE,
        ));
    }
    if past != PastFloat::InfinityOrZero {
        return None;
    }
    let mut divide = match on_zero {
        FloatOnZero::InfinityOrNan => vec![Piece::Operand(0), Piece::Sql(" / "), Piece::Operand(1)],
        FloatOnZero::Error => vec![
            Piece::Sql("if(throwIf("),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" IS NOT NULL, 'division by zero'), NULL, "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ],
        FloatOnZero::ErrorUnlessNan => vec![
            Piece::Sql("if(throwIf("),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" = "),
            Piece::Operand(0),
            Piece::Sql(", 'division by zero'), NULL, "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ],
        FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull => return None,
    };
    if width == FloatWidth::Single {
        divide.insert(0, Piece::Sql("toFloat32("));
        divide.push(Piece::Sql(")"));
    }
    Some(divide)
}

/// ClickHouse's own conversion rounds long numbers in its own way. Through text it gives the nearest number.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let nearest_by_itself = match value {
        FloatSource::Exact(NumberType::Decimal(decimal)) => {
            decimal.precision <= AGREED_PRECISION && width == FloatWidth::Double
        }
        FloatSource::Exact(NumberType::Whole(whole)) => whole.bits <= ONCE_ROUNDED_BITS,
        FloatSource::Single | FloatSource::Double => true,
    };
    let digits_rounded_once = match value {
        FloatSource::Exact(NumberType::Decimal(decimal)) => {
            decimal.precision <= ONCE_ROUNDED_PRECISION
        }
        _ => nearest_by_itself,
    };
    if rule == ToFloatRule::DigitsThenDivide && !digits_rounded_once {
        return None;
    }
    let (open, close) = match (width, rule) {
        (FloatWidth::Double, ToFloatRule::Nearest) if !nearest_by_itself => {
            ("toFloat64(toString(", "))")
        }
        (FloatWidth::Single, ToFloatRule::Nearest) if !nearest_by_itself => {
            ("toFloat32(toString(", "))")
        }
        (FloatWidth::Double, _) => ("toFloat64(", ")"),
        (FloatWidth::Single, ToFloatRule::Nearest) => ("toFloat32(", ")"),
        (FloatWidth::Single, _) => return None,
    };
    Some(vec![Piece::Sql(open), Piece::Operand(0), Piece::Sql(close)])
}
