//! `merge_match_guard`: a MERGE condition that raises where the source dialect rejects a target row matched more than once.

use sqlbabel_diagnostics::failures::constants::MERGE_ROW_MATCHED_TWICE;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::MERGE_MATCH_GUARD;

/// A condition to AND into a MERGE's ON condition: true, unless a row of `target` (its SQL and the name its columns are read by) has more than one row of `source` that meets `on` and `counted` (every match when `None`), when it raises DuckDB's own wording of that error. DuckDB 2.0.1 applies every match in turn, so the dialects that reject a second match raise here instead. The guard reads both relations before the MERGE writes either.
pub fn merge_match_guard(
    (target, target_name): (&str, &str),
    source: &str,
    (on, counted): (&str, Option<&str>),
    log: &ProvenanceLog,
) -> String {
    log.building_block(MERGE_MATCH_GUARD);
    let counted = counted
        .map(|condition| format!(" AND ({condition})"))
        .unwrap_or_default();
    format!(
        "(SELECT CASE WHEN EXISTS (SELECT 1 FROM {target} JOIN {source} ON ({on}){counted} \
         GROUP BY {target_name}.rowid HAVING count(*) > 1) \
         THEN CAST(error('{MERGE_ROW_MATCHED_TWICE}') AS BOOLEAN) ELSE true END)"
    )
}
