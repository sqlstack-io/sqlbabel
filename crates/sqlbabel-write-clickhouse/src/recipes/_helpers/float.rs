//! `float`: ClickHouse's SQL for floating-point numbers.

use sqlbabel_tree::operations::main::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal has when both ways of rounding it always agree: its digits and its power of ten are then exact in 64 bits.
const AGREED_PRECISION: u8 = 15;

/// `+`, `-` or `*`, which always answers in 64 bits. Rounding that to 32 bits gives what working in 32 bits does.
pub(crate) fn float_arithmetic(
    operator: Operator,
    width: FloatWidth,
    past: PastFloat,
) -> Option<Vec<Piece>> {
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

/// `/`, which never fails and always answers in 64 bits.
pub(crate) fn float_divide(
    width: FloatWidth,
    on_zero: FloatOnZero,
    past: PastFloat,
) -> Option<Vec<Piece>> {
    if past != PastFloat::InfinityOrZero {
        return None;
    }
    let mut divide = match on_zero {
        FloatOnZero::InfinityOrNan => vec![Piece::Operand(0), Piece::Sql(" / "), Piece::Operand(1)],
        FloatOnZero::Error => vec![
            Piece::Sql("if("),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" IS NOT NULL, throwIf("),
            Piece::Operand(1),
            Piece::Sql(" = 0, 'division by zero'), "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ],
        FloatOnZero::ErrorUnlessNan => vec![
            Piece::Sql("if("),
            Piece::Operand(1),
            Piece::Sql(" = 0 AND "),
            Piece::Operand(0),
            Piece::Sql(" = "),
            Piece::Operand(0),
            Piece::Sql(", throwIf("),
            Piece::Operand(1),
            Piece::Sql(" = 0, 'division by zero'), "),
            Piece::Operand(0),
            Piece::Sql(" / "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ],
    };
    if width == FloatWidth::Single {
        divide.insert(0, Piece::Sql("toFloat32("));
        divide.push(Piece::Sql(")"));
    }
    Some(divide)
}

/// ClickHouse's own conversion rounds a decimal in its own way. Through text it gives the nearest number.
pub(crate) fn to_float(
    value: FloatSource,
    width: FloatWidth,
    rule: ToFloatRule,
) -> Option<Vec<Piece>> {
    let through_text = matches!(value, FloatSource::Exact(NumberType::Decimal(decimal)) if decimal.precision > AGREED_PRECISION || width == FloatWidth::Single)
        && rule == ToFloatRule::Nearest;
    let (open, close) = match (width, through_text) {
        (FloatWidth::Double, false) => ("toFloat64(", ")"),
        (FloatWidth::Double, true) => ("toFloat64(toString(", "))"),
        (FloatWidth::Single, false) if rule == ToFloatRule::Nearest => ("toFloat32(", ")"),
        (FloatWidth::Single, true) => ("toFloat32(toString(", "))"),
        (FloatWidth::Single, false) => return None,
    };
    Some(vec![Piece::Sql(open), Piece::Operand(0), Piece::Sql(close)])
}
