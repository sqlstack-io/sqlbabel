//! `json_guarded`: JSON text as a VARIANT, raising where DuckDB might read it differently.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::macros::constants::JSON_CHECKED_V2;
use crate::semi_structured::_helpers::guarded::guarded_read;
use crate::semi_structured::models::PathStep;

/// Text as DuckDB `JSON`, raising where read differently, a literal the fast check clears read by `json`; only `reads`' paths are checked for repeats.
pub fn json_guarded(
    sql: &str,
    trying: bool,
    reads: Option<&[Vec<PathStep>]>,
    log: &ProvenanceLog,
) -> String {
    guarded_read(JSON_CHECKED_V2, sql, trying, reads, log)
}
