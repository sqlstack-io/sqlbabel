//! `whole_function`: Databricks's SQL for the functions of whole numbers alone.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::numbers::whole::whole_absolute;

/// The size without a sign, or a count of the 1 bits. `None` for any other operation.
pub(crate) fn whole_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::WholeAbsolute { value, result } => whole_absolute(value, result),
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
        _ => None,
    }
}
