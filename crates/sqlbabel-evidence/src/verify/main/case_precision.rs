//! The precision of a single direct clock result when the conversion declares lost digits.

use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::constants::NANOSECOND_TRUNCATION;
use sqlbabel_policy::policy::models::{DuckdbTarget, Policy};

use crate::verify::_helpers::microsecond_evidence::{Truncation, without_sub_microseconds};

/// Drop only sub-microsecond digits, always toward the past, before exact comparison.
pub(crate) fn case_precision(
    policy: &Policy,
    provenance: &Provenance,
    rows: ResultSet,
) -> Result<ResultSet, String> {
    if policy.duckdb_target != DuckdbTarget::Databricks
        || !policy.divergences.contains_key(NANOSECOND_TRUNCATION)
        || !provenance.divergences.contains_key(NANOSECOND_TRUNCATION)
        || rows.schema.fields().len() != 1
    {
        return Ok(rows);
    }
    without_sub_microseconds(&rows, &[(0, 1_000)], Truncation::Floor)
        .map(|truncated| truncated.unwrap_or(rows))
        .map_err(|error| error.to_string())
}
