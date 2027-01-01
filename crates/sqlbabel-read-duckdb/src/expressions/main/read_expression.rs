//! `read_expression`: one DuckDB expression as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::functions::any_failure::hides_a_later_side;
use crate::expressions::_helpers::reading::typed::typed;

/// What `expression` means when `columns` are what it can read.
pub fn read_expression(expression: &Expression, columns: &[TypedColumn]) -> Result<Node, Unread> {
    if hides_a_later_side(expression, columns) {
        return Err(Unread::Unsupported);
    }
    typed(expression, columns).map(|(node, _)| node)
}
