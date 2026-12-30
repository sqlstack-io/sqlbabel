//! An expression's meaning together with the type Snowflake gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::tree::models::{ColumnType, Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::divide::divide;
use crate::expressions::_helpers::names::column;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, ColumnType), Unread> {
    match expression {
        Expression::Paren(inner) => typed(&inner.this, columns),
        Expression::Column(name) if !name.join_mark => column(name, columns),
        Expression::Literal(literal) => whole_number(literal, 1),
        Expression::Neg(inner) => match &inner.this {
            Expression::Literal(literal) => whole_number(literal, -1),
            _ => Err(Unread::Unsupported),
        },
        Expression::Div(sides) => {
            divide(typed(&sides.left, columns)?, typed(&sides.right, columns)?)
        }
        _ => Err(Unread::Unsupported),
    }
}

/// A whole number, whose type has as many digits as it needs.
fn whole_number(literal: &Literal, sign: i64) -> Result<(Node, ColumnType), Unread> {
    let Literal::Number(text) = literal else {
        return Err(Unread::Unsupported);
    };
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
