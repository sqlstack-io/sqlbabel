//! `compare_with_replay`: a recorded Snowflake result against the DuckDB replay.

use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::comparison::_helpers::columns::{check_columns, row_rules};
use crate::comparison::_helpers::rows::compare_rows;
use crate::comparison::models::{Mismatch, RecordedResult, RowOrder};
use crate::values::models::ResultSet;

/// Compares names, declared types and values under the policy's comparator settings.
pub fn compare_with_replay(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    order: RowOrder,
    comparator: &ComparatorPolicy,
) -> Result<(), Mismatch> {
    check_columns(recorded, replayed, comparator)?;
    compare_rows(
        &recorded.rows,
        replayed,
        &row_rules(recorded, order, comparator),
    )
}
