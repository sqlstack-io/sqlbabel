//! `read_expression`: one Databricks expression as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::functions::seeded::{asked, seeded};
use crate::expressions::_helpers::reading::float_casts::hides_a_cast;
use crate::expressions::_helpers::reading::typed::typed;

/// What `expression` means when `columns` are what it can read.
pub fn read_expression(expression: &Expression, columns: &[TypedColumn]) -> Result<Node, Unread> {
    if let Some((function, seed)) = asked(expression) {
        return seeded(function, seed);
    }
    let (node, _) = typed(expression, columns)?;
    if hides_a_cast(&node) {
        return Err(Unread::Unsupported);
    }
    Ok(node)
}
