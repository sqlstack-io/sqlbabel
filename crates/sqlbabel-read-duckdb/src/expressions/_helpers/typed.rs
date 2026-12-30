//! An expression's meaning together with the type DuckDB gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, Operator};
use sqlbabel_tree::tree::main::read_decimal::read_decimal;
use sqlbabel_tree::tree::models::{ColumnType, DecimalConstant, Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::arithmetic::{arithmetic, negate};
use crate::expressions::_helpers::divide::divide;
use crate::expressions::_helpers::names::column;

/// Digits an INTEGER counts as beside a decimal.
const INTEGER_DIGITS: u8 = 10;
/// Digits a BIGINT counts as beside a decimal.
const BIGINT_DIGITS: u8 = 19;
/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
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
        Expression::Function(call) if is_plain(call, "add") => {
            two(Operator::Add, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "subtract") => {
            two(Operator::Subtract, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "multiply") => {
            two(Operator::Multiply, &call.args, columns)
        }
        Expression::Function(call) if is_plain(call, "decimal_division") => {
            match call.args.as_slice() {
                [left, right] => divide(typed(left, columns)?, typed(right, columns)?, None),
                [left, right, Expression::Literal(scale)] => divide(
                    typed(left, columns)?,
                    typed(right, columns)?,
                    Some(decimals(scale)?),
                ),
                _ => Err(Unread::Unsupported),
            }
        }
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

/// The same, written as a function.
fn two(
    operator: Operator,
    arguments: &[Expression],
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
    match arguments {
        [left, right] => between(operator, left, right, columns),
        _ => Err(Unread::Unsupported),
    }
}

/// Whether `call` is `name(...)` with nothing but arguments in it.
fn is_plain(call: &Function, name: &str) -> bool {
    call.name.eq_ignore_ascii_case(name)
        && call.qualified_name.is_empty()
        && call.name_clause.is_none()
        && call.on_error.is_none()
        && call.set_quantifier == SetQuantifier::None
        && !call.use_bracket_syntax
        && !call.no_parens
        && !call.quoted
        && !call.export_state
        && !call.from_separator
}

fn decimals(literal: &Literal) -> Result<u8, Unread> {
    match literal {
        Literal::Number(text) => text.parse().map_err(|_| Unread::Unsupported),
        _ => Err(Unread::Unsupported),
    }
}

fn number(literal: &Literal, sign: i64) -> Result<(Node, ColumnType), Unread> {
    match literal {
        Literal::Number(text) if text.contains('.') => decimal_number(text, sign),
        Literal::Number(text) => whole_number(text, sign),
        _ => Err(Unread::Unsupported),
    }
}

/// A number with a decimal point, whose type counts every digit written.
fn decimal_number(text: &str, sign: i64) -> Result<(Node, ColumnType), Unread> {
    let constant = read_decimal(text)?;
    let precision = u8::try_from(text.len() - 1).map_err(|_| Unread::Unsupported)?;
    if precision > MAX_PRECISION {
        return Err(Unread::Unsupported);
    }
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

/// A whole number, which DuckDB counts as an INTEGER or, when it does not fit, a BIGINT.
fn whole_number(text: &str, sign: i64) -> Result<(Node, ColumnType), Unread> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let kind = ColumnType::Decimal(DecimalType {
        precision: if number <= i64::from(i32::MAX) {
            INTEGER_DIGITS
        } else {
            BIGINT_DIGITS
        },
        scale: 0,
    });
    Ok((Node::Value(Value::Integer(number * sign)), kind))
}
