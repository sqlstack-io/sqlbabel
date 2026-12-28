//! NULL placement on a query's ORDER BY key.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::QUERY_NULL_ORDER;
use crate::steps::main::marked::marked;
use crate::steps::models::SortOrder;

/// Resolve Snowflake's NULL-high default and record the query term unless it only orders a fixture.
pub fn query_order(
    sql: &str,
    descending: bool,
    first: Option<bool>,
    log: &ProvenanceLog,
) -> String {
    let order = SortOrder {
        descending,
        first: first.unwrap_or(descending),
    };
    if log.is_muted() {
        return order.term(sql);
    }
    log.building_block(QUERY_NULL_ORDER);
    marked(order.step().id, &[sql], &[], log).unwrap_or_else(|_| order.term(sql))
}
