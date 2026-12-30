//! `float`: BigQuery's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// `+`, `-` or `*`. BigQuery has only 64-bit numbers, and fails on an answer too large for them.
pub(crate) fn float_arithmetic(
    operator: Operator,
    width: FloatWidth,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double || past != PastFloat::ErrorOrZero {
        return None;
    }
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/` fails on zero and on an answer that is too large. `IEEE_DIVIDE` never fails.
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
        _ => None,
    }
}

/// The nearest number is what a cast gives. ClickHouse's way of rounding a decimal is written out: all the digits as a whole number, then divided. BigQuery holds every 32-bit number as it is.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let (open, close) = match (value, width) {
        (FloatSource::Single, FloatWidth::Double) => return Some(vec![Piece::Operand(0)]),
        (_, FloatWidth::Double) => ("CAST(", " AS FLOAT64)"),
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
