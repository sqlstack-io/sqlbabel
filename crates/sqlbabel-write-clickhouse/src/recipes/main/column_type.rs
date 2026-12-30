//! `column_type`: the ClickHouse column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{NumberType, WholeType};

/// The same type. `None` for a size ClickHouse does not have.
pub fn column_type(kind: WholeType) -> Option<NumberType> {
    match kind.bits {
        8 | 16 | 32 | 64 | 128 | 256 => Some(NumberType::Whole(kind)),
        _ => None,
    }
}
