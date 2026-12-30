//! `column_type`: the DuckDB column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{NumberType, WholeType};

/// The same type. `None` when DuckDB has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<NumberType> {
    match kind.bits {
        8 | 16 | 32 | 64 | 128 => Some(NumberType::Whole(kind)),
        _ => None,
    }
}
