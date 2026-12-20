//! `merge_match_guard`: a MERGE condition that raises where the source dialect rejects a target row matched more than once.

use sqlbabel_diagnostics::failures::constants::MERGE_ROW_MATCHED_TWICE;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{MERGE_GUARD_ROWID_COLUMN, MERGE_MATCH_GUARD};

/// A condition to AND into a MERGE's ON condition: true, unless a row of `target` (its SQL and the name its columns are read by) has more than one row of `source` that meets `on` and, of those joined rows, `counted` (every match when `None`), when it raises DuckDB's own wording of that error. DuckDB 2.0.1 applies every match in turn, so the dialects that reject a second match raise here instead. The guard reads both relations before the MERGE writes either, and tests `counted` only on joined rows, as the MERGE tests its clause conditions. It tells target rows apart by DuckDB's `rowid`, which a column of that name hides, so a target with one (among `target_columns`) is refused with the reason returned.
pub fn merge_match_guard<'a>(
    (target, target_name, target_columns): (&str, &str, impl IntoIterator<Item = &'a str>),
    source: &str,
    (on, counted): (&str, Option<&str>),
    log: &ProvenanceLog,
) -> Result<String, &'static str> {
    if target_columns
        .into_iter()
        .any(|column| column.eq_ignore_ascii_case("rowid"))
    {
        return Err(MERGE_GUARD_ROWID_COLUMN);
    }
    log.building_block(MERGE_MATCH_GUARD);
    let counted = counted.map_or_else(
        || "count(*)".to_owned(),
        |condition| format!("count(CASE WHEN ({condition}) THEN 1 END)"),
    );
    Ok(format!(
        "(SELECT CASE WHEN EXISTS (SELECT 1 FROM {target} JOIN {source} ON ({on}) \
         GROUP BY {target_name}.rowid HAVING {counted} > 1) \
         THEN CAST(error('{MERGE_ROW_MATCHED_TWICE}') AS BOOLEAN) ELSE true END)"
    ))
}
