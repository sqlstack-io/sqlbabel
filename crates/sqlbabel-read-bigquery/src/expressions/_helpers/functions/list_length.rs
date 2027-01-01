//! `ML.LP_NORM`.

use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::{DataType, Expression};
use sqlbabel_tree::operations::models::{FloatWidth, LengthOf, ListNulls, Operation, PastFloat};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::models::Kind;

/// What comes before the function's name.
const MODELS: &str = "ML";
/// The function.
const NORM: &str = "LP_NORM";
/// The degrees that are read, as they are written, and what each measures.
const DEGREES: [(&str, LengthOf); 4] = [
    ("1", LengthOf::Sizes),
    ("1.0", LengthOf::Sizes),
    ("2", LengthOf::Squares),
    ("2.0", LengthOf::Squares),
];

/// What is measured and the list, when `expression` is this function with a written degree of 1, 2 or infinity.
pub(crate) fn asked(expression: &Expression) -> Option<(LengthOf, &Expression)> {
    let Expression::Function(call) = expression else {
        return None;
    };
    let [model, name] = call.qualified_name.as_slice() else {
        return None;
    };
    let plain = Function {
        qualified_name: Vec::new(),
        name: name.name.clone(),
        ..call.as_ref().clone()
    };
    let is_norm = !model.quoted
        && !name.quoted
        && model.name.eq_ignore_ascii_case(MODELS)
        && is_plain(&plain, NORM);
    match call.args.as_slice() {
        [list, degree] if is_norm => Some((measured(degree)?, list)),
        _ => None,
    }
}

fn measured(degree: &Expression) -> Option<LengthOf> {
    if let Expression::Cast(cast) = degree {
        let Expression::Literal(literal) = &cast.this else {
            return None;
        };
        let Literal::String(text) = literal.as_ref() else {
            return None;
        };
        let is_plain = cast.format.is_none() && cast.default.is_none();
        let is_float = matches!(cast.to, DataType::Double { .. });
        return (is_plain && is_float && text.eq_ignore_ascii_case("inf"))
            .then_some(LengthOf::Largest);
    }
    let Expression::Literal(literal) = degree else {
        return None;
    };
    let Literal::Number(text) = literal.as_ref() else {
        return None;
    };
    DEGREES
        .iter()
        .find(|(written, _)| written == text)
        .map(|(_, of)| *of)
}

/// It is infinity past the limits of floating point, and is read only for a list of 64-bit numbers.
pub(crate) fn list_length(
    of: LengthOf,
    (list, kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if kind != Kind::DoubleList {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::ListLength {
            of,
            past: PastFloat::InfinityOrZero,
            nulls: ListNulls::Possible,
        },
        operands: vec![list],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
