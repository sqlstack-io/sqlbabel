//! `read_expression`: one Databricks expression as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::functions::seeded::{asked, seeded};
use crate::expressions::_helpers::reading::typed::typed;

/// What `expression` means when `columns` are what it can read.
pub fn read_expression(expression: &Expression, columns: &[TypedColumn]) -> Result<Node, Unread> {
    match asked(expression) {
        Some((function, seed)) => seeded(function, seed),
        None => typed(expression, columns).map(|(node, _)| node),
    }
}
