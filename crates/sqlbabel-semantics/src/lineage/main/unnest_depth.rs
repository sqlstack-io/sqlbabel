//! `unnest_depth`: the number of list and struct levels removed by UNNEST.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;

/// One by default, unlimited for recursive expansion and unknown for a dynamic option.
pub(crate) fn unnest_depth(args: &[Expression]) -> Option<usize> {
    let option = match args {
        [_] => return Some(1),
        [_, Expression::NamedArgument(option)] => option,
        _ => return None,
    };
    match &option.value {
        Expression::Boolean(value) if option.name.name.eq_ignore_ascii_case("recursive") => {
            Some(if value.value { usize::MAX } else { 1 })
        }
        Expression::Literal(value) if option.name.name.eq_ignore_ascii_case("max_depth") => {
            let Literal::Number(number) = value.as_ref() else {
                return None;
            };
            match number.parse() {
                Ok(depth) if depth > 0 => Some(depth),
                _ => None,
            }
        }
        _ => None,
    }
}
