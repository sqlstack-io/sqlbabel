//! An expression's meaning together with the type Snowflake gives it.

use std::num::FpCategory;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, FloatWidth, OnZero, Operator};
use sqlbabel_tree::tree::main::failures::marked_beside_null::marked_beside_null;
use sqlbabel_tree::tree::main::numbers::read_decimal::read_decimal;
use sqlbabel_tree::tree::main::numbers::read_double::read_double;
use sqlbabel_tree::tree::main::shapes::are_measured_inside::are_measured_inside;
use sqlbabel_tree::tree::main::shapes::is_root_of_column::is_root_of_column;
use sqlbabel_tree::tree::models::{
    ColumnType, DecimalConstant, DoubleConstant, Node, TypedColumn, Unread, Value,
};

use crate::expressions::_helpers::functions::absolute::{absolute, sign};
use crate::expressions::_helpers::functions::extreme;
use crate::expressions::_helpers::functions::power::{power, square};
use crate::expressions::_helpers::functions::round::{is_plain, round};
use crate::expressions::_helpers::functions::square_root::square_root;
use crate::expressions::_helpers::operators::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::operators::divide::divide;
use crate::expressions::_helpers::operators::safe::{divisor, safe_function};
use crate::expressions::_helpers::operators::whole_divide::{asked, remainder};
use crate::expressions::_helpers::reading::names::column;

/// A number other than zero smaller than this needs more than 38 decimals.
const LEAST_EXACT: f64 = 1e-39;
/// A number of this size or more needs more than 38 digits before the point.
const MOST_EXACT: f64 = 1e39;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
    if let Some((left, right)) = asked(expression) {
        let (right, on_zero) = divisor(right, OnZero::Error);
        return remainder(typed(left, columns)?, typed(right, columns)?, on_zero);
    }
    if let Some((asked, arguments)) = extreme::asked(expression) {
        let sides = arguments
            .iter()
            .map(|argument| typed(argument, columns))
            .collect::<Result<Vec<_>, _>>()?;
        return extreme::extreme(asked, sides);
    }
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
        Expression::Function(call) if is_plain(call, "ABS") => match call.args.as_slice() {
            [value] => absolute(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "SIGN") => match call.args.as_slice() {
            [value] => sign(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "SQRT") => match call.args.as_slice() {
            [value] => square_root(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Function(call) if is_plain(call, "POWER") || is_plain(call, "POW") => {
            match call.args.as_slice() {
                [base, exponent] => power(typed(base, columns)?, typed(exponent, columns)?),
                _ => Err(Unread::Unsupported),
            }
        }
        Expression::Function(call) if is_plain(call, "SQUARE") => match call.args.as_slice() {
            [value] => square(typed(value, columns)?),
            _ => Err(Unread::Unsupported),
        },
        Expression::Div(sides) => {
            let (right, on_zero) = divisor(&sides.right, OnZero::Error);
            divide(
                typed(&sides.left, columns)?,
                typed(right, columns)?,
                on_zero,
            )
        }
        Expression::Function(call) => match (safe_function(call), call.args.as_slice()) {
            (Some(on_zero), [left, right]) => {
                let (left, right) = (typed(left, columns)?, typed(right, columns)?);
                if !are_measured_inside(&left.0, &right.0, is_root_of_column) {
                    return Err(Unread::Unsupported);
                }
                let (node, kind) = divide(left, right, on_zero)?;
                Ok((marked_beside_null(node), kind))
            }
            _ => round(call, columns),
        },
        _ => Err(Unread::Unsupported),
    }
}

fn between(
    operator: Operator,
    left: &Expression,
    right: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
    arithmetic(operator, typed(left, columns)?, typed(right, columns)?)
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, ColumnType), Unread> {
    match literal {
        Literal::Number(text) if text.contains(['e', 'E']) => {
            decimal_number(text, sign).or_else(|_| float_number(text, sign))
        }
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point or an exponent. Snowflake drops the zeros at its end and counts one digit before the point even when there is none.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, ColumnType), Unread> {
    let mut constant = read_decimal(text)?;
    while constant.scale > 0 && constant.unscaled % 10 == 0 {
        constant.unscaled /= 10;
        constant.scale -= 1;
    }
    let digits = constant.unscaled.to_string().len();
    let precision = u8::try_from(digits)
        .map_err(|_| Unread::Unsupported)?
        .max(constant.scale + 1);
    let kind = ColumnType::Decimal(DecimalType {
        precision,
        scale: constant.scale,
    });
    let value = Value::Decimal(DecimalConstant {
        unscaled: constant.unscaled * i128::from(sign),
        scale: constant.scale,
    });
    Ok((Node::Value(value), kind))
}

/// A number with an exponent that no 38 digits hold, which is floating point. Nearer the edge Snowflake counts the zeros as written, so those are not read.
fn float_number(text: &str, sign: i64) -> Result<(Node, ColumnType), Unread> {
    let value = f64::from_bits(read_double(text)?.bits);
    let is_zero = value.classify() == FpCategory::Zero;
    if is_zero || (LEAST_EXACT..MOST_EXACT).contains(&value) {
        return Err(Unread::Unsupported);
    }
    let bits = if sign < 0 { -value } else { value }.to_bits();
    let kind = ColumnType::Float(FloatWidth::Double);
    Ok((Node::Value(Value::Double(DoubleConstant { bits })), kind))
}

/// A whole number, whose type has as many digits as it needs.
fn whole_number(text: &str, sign: i64) -> Result<(Node, ColumnType), Unread> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let digits = number.to_string().len();
    let kind = ColumnType::Decimal(DecimalType {
        precision: u8::try_from(digits).map_err(|_| Unread::Unsupported)?,
        scale: 0,
    });
    Ok((Node::Value(Value::Integer(number * sign)), kind))
}
