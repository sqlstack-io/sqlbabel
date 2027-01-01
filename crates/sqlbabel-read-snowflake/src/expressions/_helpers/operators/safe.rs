//! Divides that do not fail on zero.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::OnZero;

use crate::expressions::_helpers::functions::round::is_plain;

/// Each function that divides its two arguments, and what it does on zero.
const FUNCTIONS: [(&str, OnZero); 2] = [
    ("DIV0", OnZero::Zero),
    ("DIV0NULL", OnZero::ZeroEvenIfDivisorNull),
];

/// What `call` does on zero, when it is one of those functions.
pub(crate) fn safe_function(call: &Function) -> Option<OnZero> {
    FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .map(|(_, on_zero)| on_zero)
}

/// What is divided by, and what a zero there does: NULL when `divisor` is `NULLIF(value, 0)`, else `own`. A number written in the query is not looked for there, as NULLIF can change its type.
pub(crate) fn divisor(divisor: &Expression, own: OnZero) -> (&Expression, OnZero) {
    match divisor {
        Expression::Paren(inner) => self::divisor(&inner.this, own),
        Expression::Function(call) if is_plain(call, "nullif") => match call.args.as_slice() {
            [value, Expression::Literal(zero)]
                if matches!(&**zero, Literal::Number(text) if text == "0")
                    && !is_written(value) =>
            {
                (value, OnZero::Null)
            }
            _ => (divisor, own),
        },
        _ => (divisor, own),
    }
}

fn is_written(value: &Expression) -> bool {
    match value {
        Expression::Paren(inner) => is_written(&inner.this),
        Expression::Neg(inner) | Expression::Pos(inner) => is_written(&inner.this),
        Expression::Literal(_) => true,
        _ => false,
    }
}
