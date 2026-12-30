//! `column_type`: the DuckDB column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{NumberType, WholeType};

/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;

/// The same type. `None` when DuckDB has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<NumberType> {
    (kind.bits <= MAX_BITS).then_some(NumberType::Whole(kind))
}
