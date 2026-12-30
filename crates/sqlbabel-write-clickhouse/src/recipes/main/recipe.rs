//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

/// ClickHouse's SQL for `operation`, or `None` when it is not written yet.
pub fn recipe(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::ExactDivide { .. } => None,
    }
}
