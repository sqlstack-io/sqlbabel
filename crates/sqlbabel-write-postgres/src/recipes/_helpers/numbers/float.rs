//! `float`: PostgreSQL's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::sql::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// `+`, `-` or `*`, which fails on an answer too large or too small for its width.
pub(crate) fn float_arithmetic(operator: Operator, past: PastFloat) -> Option<Vec<Piece>> {
    if past != PastFloat::Error {
        return None;
    }
    Some(vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ])
}

/// `/`, which fails on zero unless the dividend is NaN. Every branch keeps the width. To fail there too, NaN over zero becomes 1 over zero: a `0 / 0` written out would fail while PostgreSQL plans the query, whatever the rows hold.
pub(crate) fn float_divide(
    width: FloatWidth,
    on_zero: FloatOnZero,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if past != PastFloat::Error {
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
            Piece::Sql(" AS text), 1) = '-' THEN '-inf' ELSE 'inf' END AS "),
            Piece::Sql(match width {
                FloatWidth::Double => "float8",
                FloatWidth::Single => "real",
            }),
            Piece::Sql(") ELSE "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(" END"),
        ],
        FloatOnZero::Error => vec![
            Piece::Sql("CASE WHEN "),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" = 'NaN' THEN 1 ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END / "),
            Piece::Operand(1),
        ],
        FloatOnZero::ErrorUnlessNan => own,
        FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull => return None,
    })
}

/// The nearest number is what a cast gives. ClickHouse's way of rounding a decimal is written out: all the digits as a whole number, then divided.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let (open, close) = match width {
        FloatWidth::Double => ("CAST(", " AS float8)"),
        FloatWidth::Single => ("CAST(", " AS real)"),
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
        Piece::Sql(" * 1e"),
        Piece::Number(decimal.scale.into()),
        Piece::Sql(" AS float8) / 1e"),
        Piece::Number(decimal.scale.into()),
        Piece::Sql("::float8"),
    ])
}
