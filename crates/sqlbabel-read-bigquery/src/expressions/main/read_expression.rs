//! `read_expression`: one BigQuery expression as a tree.

use sqlbabel_syntax::Expression;
use sqlbabel_tree::tree::main::numbers::marked_zero_sign::marked_zero_sign;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::reading::typed::typed;

/// What `expression` means when `columns` are what it can read.
pub fn read_expression(expression: &Expression, columns: &[TypedColumn]) -> Result<Node, Unread> {
    typed(expression, columns).map(|(node, _)| marked_zero_sign(node))
}
