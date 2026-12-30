//! An expression's meaning together with the type BigQuery gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, Operator, WholeType};
use sqlbabel_tree::tree::main::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::read_double::read_double;
use sqlbabel_tree::tree::models::{
    DecimalConstant, DoubleConstant, Node, TypedColumn, Unread, Value,
};

use crate::expressions::_helpers::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::divide::divide;
use crate::expressions::_helpers::names::column;
use crate::expressions::_helpers::round::round;
use crate::expressions::models::Kind;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    match expression {
        Expression::Paren(inner) => typed(&inner.this, columns),
        Expression::Column(name) if !name.join_mark => column(name, columns),
        Expression::Literal(literal) => number(literal, 1),
        Expression::Neg(inner) => match &inner.this {
            Expression::Literal(literal) => number(literal, -1),
            other => negate(typed(other, columns)?),
        },
        Expression::Pos(inner) => typed(&inner.this, columns),
        Expression::Add(sides) => between(Operator::Add, &sides.left, &sides.right, columns),
        Expression::Sub(sides) => between(Operator::Subtract, &sides.left, &sides.right, columns),
        Expression::Mul(sides) => between(Operator::Multiply, &sides.left, &sides.right, columns),
        Expression::Div(sides) => {
            divide(typed(&sides.left, columns)?, typed(&sides.right, columns)?)
        }
        Expression::Function(call) => round(call, columns),
        _ => Err(Unread::Unsupported),
    }
}

fn between(
    operator: Operator,
    left: &Expression,
    right: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
    arithmetic(operator, typed(left, columns)?, typed(right, columns)?)
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['e', 'E']) => float_number(text, sign),
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point, which is exact only beside a NUMERIC.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_decimal(text)?;
    let digits = constant.unscaled.to_string().len();
    let precision = u8::try_from(digits)
        .map_err(|_| Unread::Unsupported)?
        .max(constant.scale);
    let kind = Kind::DecimalNumber(DecimalType {
        precision,
        scale: constant.scale,
    });
    let value = Value::Decimal(DecimalConstant {
        unscaled: constant.unscaled * i128::from(sign),
        scale: constant.scale,
    });
    Ok((Node::Value(value), kind))
}

fn whole_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let digits = u8::try_from(number.to_string().len()).map_err(|_| Unread::Unsupported)?;
    let kind = WholeType {
        bits: 64,
        signed: true,
    };
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(digits, kind),
    ))
}

/// A number with an exponent, which is floating point except beside a NUMERIC.
fn float_number(text: &str, sign: i64) -> Result<(Node, Kind), Unread> {
    let constant = read_double(text)?;
    let value = f64::from_bits(constant.bits);
    let bits = if sign < 0 { -value } else { value }.to_bits();
    Ok((
        Node::Value(Value::Double(DoubleConstant { bits })),
        Kind::DoubleNumber,
    ))
}
