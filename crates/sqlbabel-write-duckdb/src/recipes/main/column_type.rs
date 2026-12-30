//! `column_type`: the DuckDB column type each whole-number type becomes.

use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::tree::models::ColumnType;

/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;

/// The same type. `None` when DuckDB has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<ColumnType> {
    (kind.bits <= MAX_BITS).then_some(ColumnType::Whole(kind))
}
