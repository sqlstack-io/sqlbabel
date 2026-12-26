//! How a step proof's query groups its input rows.

use crate::steps::constants::WINDOW_FAMILY;

/// The proof query's grouping over `operands` and the column it orders results by: an aggregate step's rows grouped by their group id, one result per group in id order; any other step's rows each alone, in row order.
pub fn proof_grouping(operands: &[(&str, &str)]) -> (String, String) {
    match operands
        .iter()
        .position(|(_, family)| *family == WINDOW_FAMILY)
    {
        Some(k) => (format!(" GROUP BY c{k}"), format!("c{k}")),
        None => (String::new(), "ordinal".to_owned()),
    }
}
