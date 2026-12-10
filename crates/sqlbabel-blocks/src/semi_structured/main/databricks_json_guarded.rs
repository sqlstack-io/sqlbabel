//! `databricks_json_guarded`: JSON text as DuckDB reads it, raising where Databricks's JSON reader might read it differently.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::macros::constants::DATABRICKS_JSON_CHECKED_V1;
use crate::semi_structured::_helpers::guarded::guarded_read;
use crate::semi_structured::models::PathStep;

/// Text as DuckDB `JSON` as `json_guarded` reads it, but admitting the exponents and zero fractions Databricks reads as DuckDB does; only `reads`' paths are checked for repeats.
pub fn databricks_json_guarded(
    sql: &str,
    trying: bool,
    reads: Option<&[Vec<PathStep>]>,
    log: &ProvenanceLog,
) -> String {
    guarded_read(DATABRICKS_JSON_CHECKED_V1, sql, trying, reads, log)
}
