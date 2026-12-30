//! `write_sql`: the one way a tree becomes SQL.

use crate::tree::models::Node;
use crate::writing::_helpers::emission::emit;
use crate::writing::errors::Refusal;
use crate::writing::models::{Recipes, Warehouse};

/// Writes `node` for `warehouse`, or refuses.
pub fn write_sql(node: &Node, warehouse: Warehouse, recipes: Recipes) -> Result<String, Refusal> {
    emit(node, warehouse, recipes)
}
