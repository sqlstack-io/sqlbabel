//! `float`: DuckDB's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::sql::null_past_float::null_past_float;
use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// What is written around a number to ask whether it is infinite.
const INFINITE: [&str; 2] = ["isinf(", ")"];
/// What is written around a number to ask whether it is not infinite or NaN.
const FINITE: [&str; 2] = ["isfinite(", ")"];

/// `+`, `-` or `*`, in the width of its operands.
pub(crate) fn float_arithmetic(operator: Operator, past: PastFloat) -> Option<Vec<Piece>> {
    if past == PastFloat::NullOrZero {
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
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/`, which gives infinity or NaN on zero.
pub(crate) fn float_divide(on_zero: FloatOnZero, past: PastFloat) -> Option<Vec<Piece>> {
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
    if past != PastFloat::InfinityOrZero {
        return None;
    }
    let own = vec![Piece::Operand(0), Piece::Sql(" / "), Piece::Operand(1)];
    Some(match on_zero {
        FloatOnZero::InfinityOrNan => own,
        FloatOnZero::Error => vec![
            Piece::Sql("CASE WHEN "),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" IS NOT NULL THEN error('division by zero') ELSE "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(" END"),
        ],
        FloatOnZero::ErrorUnlessNan => vec![
            Piece::Sql("CASE WHEN "),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" <> 'NaN' THEN error('division by zero') ELSE "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(" END"),
        ],
        FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull => return None,
    })
}

/// The nearest number is what a cast gives. ClickHouse's way of rounding a decimal is written out: the digits as text without the point, then divided.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let (open, close) = match width {
        FloatWidth::Double => ("CAST(", " AS DOUBLE)"),
        FloatWidth::Single => ("CAST(", " AS FLOAT)"),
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
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(decimal.precision.into()),
        Piece::Sql(","),
        Piece::Number(decimal.scale.into()),
        Piece::Sql(")) AS VARCHAR), '.', '') AS DOUBLE) / 1e"),
        Piece::Number(decimal.scale.into()),
        Piece::Sql(""),
    ])
}
