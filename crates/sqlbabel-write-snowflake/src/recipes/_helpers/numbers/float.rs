//! `float`: Snowflake's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::sql::null_past_float::null_past_float;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// The most bits of a whole number that is the same in 32-bit and 64-bit floating point, whichever numbers of that size there are.
const SAME_IN_SINGLE: u16 = 16;

/// What is written around a number to ask whether it is infinite.
const INFINITE: [&str; 2] = ["ABS(", ") = 'inf'::FLOAT"];
/// What is written around a number to ask whether it is not infinite or NaN.
const FINITE: [&str; 2] = ["ABS(", ") < 'inf'::FLOAT"];

/// `+`, `-` or `*`. Snowflake has only 64-bit numbers.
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
    if width != FloatWidth::Double || past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/`, which fails on zero.
pub(crate) fn float_divide(
    width: FloatWidth,
    on_zero: FloatOnZero,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if past == PastFloat::NullOrZero && on_zero == FloatOnZero::Null {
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
    if width != FloatWidth::Double || past != PastFloat::InfinityOrZero {
        return None;
    }
    let own = vec![Piece::Operand(0), Piece::Sql(" / "), Piece::Operand(1)];
    Some(match on_zero {
        FloatOnZero::InfinityOrNan => vec![
            Piece::Sql("CASE WHEN "),
            Piece::Operand(1),
            Piece::Sql(" = 0 THEN "),
            Piece::Operand(0),
            Piece::Sql(" * CAST(CASE WHEN LEFT(CAST("),
            Piece::Operand(1),
            Piece::Sql(" AS VARCHAR), 1) = '-' THEN '-inf' ELSE 'inf' END AS FLOAT) ELSE "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(" END"),
        ],
        FloatOnZero::Error => own,
        FloatOnZero::ErrorUnlessNan => vec![
            Piece::Sql("CASE WHEN "),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" = 'NaN' THEN "),
            Piece::Operand(0),
            Piece::Sql(" ELSE "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(" END"),
        ],
        FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull => return None,
    })
}

/// The nearest number is what a cast gives. ClickHouse's way of rounding a decimal is written out: the digits as text without the point, then divided. Snowflake holds every 32-bit number as it is, so a whole number that 32 bits hold exactly needs no rounding to them.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let (open, close) = match (value, width) {
        (FloatSource::Single, FloatWidth::Double) => return Some(vec![Piece::Operand(0)]),
        (_, FloatWidth::Double) => ("CAST(", " AS FLOAT)"),
        (FloatSource::Exact(NumberType::Whole(whole)), FloatWidth::Single)
            if whole.bits <= SAME_IN_SINGLE =>
        {
            ("CAST(", " AS FLOAT)")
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
        Piece::Sql("CAST(REPLACE(CAST(CAST("),
        Piece::Operand(0),
        Piece::Sql(" AS NUMBER("),
        Piece::Number(decimal.precision.into()),
        Piece::Sql(","),
        Piece::Number(decimal.scale.into()),
        Piece::Sql(")) AS VARCHAR), '.', '') AS FLOAT) / 1e"),
        Piece::Number(decimal.scale.into()),
        Piece::Sql("::FLOAT"),
    ])
}
