//! `arrayProduct`.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{
    EmptyProduct, FloatWidth, ListNulls, Operation, PastFloat,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The list, when `expression` is this function.
pub(crate) fn asked(expression: &Expression) -> Option<&Expression> {
    match expression {
        Expression::Function(call) if is_plain(call, "arrayProduct") => {
            match call.args.as_slice() {
                [list] => Some(list),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Any other list of numbers is refused: it wraps whole numbers round and works on decimals and 32-bit numbers in another way.
pub(crate) fn list_product((list, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    if kind != Kind::DoubleList {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::ListProduct {
            empty: EmptyProduct::Zero,
            past: PastFloat::InfinityOrZero,
            nulls: ListNulls::Never,
        },
        operands: vec![list],
    };
    Ok((node, Kind::Float(FloatWidth::Double)))
}
