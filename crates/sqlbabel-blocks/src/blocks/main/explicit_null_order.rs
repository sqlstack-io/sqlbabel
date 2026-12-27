//! `explicit_null_order`: a sort key with NULL placement spelled out; Snowflake's default puts NULLs high.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::EXPLICIT_NULL_ORDER;
use crate::steps::models::SortOrder;

/// A sort key with NULL placement spelled out; Snowflake's default puts NULLs high.
pub fn explicit_null_order(
    sql: &str,
    descending: bool,
    nulls_first: Option<bool>,
    log: &ProvenanceLog,
) -> String {
    log.building_block(EXPLICIT_NULL_ORDER);
    let order = SortOrder {
        descending,
        first: nulls_first.unwrap_or(descending),
    };
    order.term(sql)
}
