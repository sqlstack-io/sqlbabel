//! `column_type`: the ClickHouse column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{NumberType, WholeType};

/// The most bits a ClickHouse whole number has.
const MAX_BITS: u16 = 256;

/// The same type. `None` when ClickHouse has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<NumberType> {
    (kind.bits <= MAX_BITS).then_some(NumberType::Whole(kind))
}
