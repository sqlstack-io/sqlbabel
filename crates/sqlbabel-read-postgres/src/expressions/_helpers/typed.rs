//! An expression's meaning together with the type PostgreSQL gives it.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread, Value};

use crate::expressions::_helpers::divide::divide;
use crate::expressions::_helpers::names::column;
use crate::expressions::models::Kind;

pub(crate) fn typed(
    expression: &Expression,
    columns: &[TypedColumn],
) -> Result<(Node, Kind), Unread> {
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

fn whole_number(literal: &Literal, sign: i64) -> Result<(Node, Kind), Unread> {
    let Literal::Number(text) = literal else {
        return Err(Unread::Unsupported);
    };
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unread::Unsupported);
    }
    let number: i64 = text.parse().map_err(|_| Unread::Unsupported)?;
    let digits = u8::try_from(number.to_string().len()).map_err(|_| Unread::Unsupported)?;
    Ok((
        Node::Value(Value::Integer(number * sign)),
        Kind::WholeNumber(digits),
    ))
}
