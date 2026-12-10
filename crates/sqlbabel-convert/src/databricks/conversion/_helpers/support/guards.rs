//! The divergences the runtime guards of emitted DuckDB SQL stand for.

use sqlbabel_diagnostics::provenance::constants::QUERY_CONSTRUCT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::databricks::conversion::constants::GUARD_DIVERGENCES;

/// Records in `log`, on `construct`, the divergence of each runtime guard `emitted` writes beyond those its `inputs` already hold: the guard raises where no rule of that construct reads a value as Databricks does, never returning a different value.
pub(crate) fn log_added_guards(
    emitted: &str,
    inputs: &[&str],
    (construct, log): (&str, &ProvenanceLog),
) {
    for (guard, divergence) in GUARD_DIVERGENCES {
        let held: usize = inputs.iter().map(|sql| sql.matches(guard).count()).sum();
        if emitted.matches(guard).count() > held {
            log.divergence(divergence, construct);
        }
    }
}

/// Records in `log`, on the whole query, the divergence of each runtime guard `sql` holds that no construct's rule recorded where it wrote it.
pub(crate) fn log_guard_divergences(sql: &str, log: &ProvenanceLog) {
    let recorded = log.snapshot().divergences;
    for (guard, divergence) in GUARD_DIVERGENCES {
        if sql.contains(guard) && !recorded.contains_key(*divergence) {
            log.divergence(divergence, QUERY_CONSTRUCT);
        }
    }
}
