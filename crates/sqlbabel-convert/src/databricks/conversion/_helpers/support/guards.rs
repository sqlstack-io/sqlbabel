//! The divergences the runtime guards of emitted DuckDB SQL stand for.

use sqlbabel_diagnostics::provenance::constants::QUERY_CONSTRUCT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::databricks::conversion::constants::GUARD_DIVERGENCES;

/// Records in `log` the divergence of each runtime guard `sql` holds: the guard raises where no rule reads a value as Databricks does, never returning a different value.
pub(crate) fn log_guard_divergences(sql: &str, log: &ProvenanceLog) {
    for (guard, divergence) in GUARD_DIVERGENCES {
        if sql.contains(guard) {
            log.divergence(divergence, QUERY_CONSTRUCT);
        }
    }
}
