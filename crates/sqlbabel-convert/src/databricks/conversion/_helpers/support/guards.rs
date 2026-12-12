//! The divergences the runtime guards of emitted DuckDB SQL stand for.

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
