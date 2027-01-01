//! `float`: BigQuery's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::safe::own_function;

/// The most bits of a whole number that is the same in 32-bit and 64-bit floating point, whichever numbers of that size there are.
const SAME_IN_SINGLE: u16 = 16;

/// `+`, `-` or `*`. BigQuery has only 64-bit numbers, and fails on an answer too large for them.
pub(crate) fn float_arithmetic(
    operator: Operator,
    width: FloatWidth,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double {
        return None;
    }
    if past == PastFloat::NullOrZero {
        return Some(own_function(operator));
    }
    if past != PastFloat::ErrorOrZero {
        return None;
    }
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/` fails on zero and on an answer that is too large. `IEEE_DIVIDE` never fails, and `SAFE_DIVIDE` gives NULL for both.
pub(crate) fn float_divide(
    width: FloatWidth,
    on_zero: FloatOnZero,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double {
        return None;
    }
    match (on_zero, past) {
        (FloatOnZero::InfinityOrNan, PastFloat::InfinityOrZero) => Some(vec![
            Piece::Sql("IEEE_DIVIDE("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ]),
        (FloatOnZero::Error, PastFloat::ErrorOrZero) => Some(vec![
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
        ]),
        (FloatOnZero::ErrorUnlessNan, PastFloat::ErrorOrZero) => Some(vec![
            Piece::Sql("IF("),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND IS_NAN("),
            Piece::Operand(0),
            Piece::Sql("), "),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ]),
        (FloatOnZero::Null, PastFloat::NullOrZero) => Some(vec![
            Piece::Sql("SAFE_DIVIDE("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ]),
        _ => None,
    }
}

/// The nearest number is what a cast gives. ClickHouse's way of rounding a decimal is written out: all the digits as a whole number, then divided. BigQuery holds every 32-bit number as it is, so a whole number that 32 bits hold exactly needs no rounding to them.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let (open, close) = match (value, width) {
        (FloatSource::Single, FloatWidth::Double) => return Some(vec![Piece::Operand(0)]),
        (_, FloatWidth::Double) => ("CAST(", " AS FLOAT64)"),
        (FloatSource::Exact(NumberType::Whole(whole)), FloatWidth::Single)
            if whole.bits <= SAME_IN_SINGLE =>
        {
            ("CAST(", " AS FLOAT64)")
        }
        (_, FloatWidth::Single) => return None,
    };
    let decimal = match (value, rule) {
        (FloatSource::Exact(NumberType::Decimal(decimal)), ToFloatRule::DigitsThenDivide)
            if width == FloatWidth::Double =>
        {
            decimal
        }
        (_, ToFloatRule::DigitsThenDivide | ToFloatRule::LongDigitsThenDivide) => return None,
        (_, ToFloatRule::Nearest) => {
            return Some(vec![Piece::Sql(open), Piece::Operand(0), Piece::Sql(close)]);
        }
    };
    Some(vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(" * BIGNUMERIC '1e"),
        Piece::Number(decimal.scale.into()),
        Piece::Sql("' AS FLOAT64) / 1e"),
        Piece::Number(decimal.scale.into()),
    ])
}
