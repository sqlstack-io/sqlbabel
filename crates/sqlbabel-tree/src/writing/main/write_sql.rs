//! `write_sql`: the one way a tree becomes SQL.

use crate::operations::models::Operation;
use crate::tree::models::Node;
use crate::writing::_helpers::emission::emit;
use crate::writing::errors::Refusal;
use crate::writing::models::{Piece, Warehouse};

/// Writes `node` for `warehouse`, or refuses. `recipe` gives the warehouse's SQL for an operation, or `None` when it is not written yet. It is a function pointer, which cannot carry a value from run time into the SQL.
pub fn write_sql(
    node: &Node,
    warehouse: Warehouse,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Result<String, Refusal> {
    emit(node, warehouse, recipe)
}
