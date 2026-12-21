//! `merge_first_match`: a MERGE clause condition that holds for one match of each target row.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{MERGE_FIRST_MATCH, MERGE_FIRST_MATCH_ROWID_COLUMN};

/// A condition to AND into a MERGE's WHEN MATCHED clause: true for the match of each row of `target` with the first row of `source` (by DuckDB's `rowid`) that meets `on`. Each relation is given by its SQL and the name its columns are read by. DuckDB 2.0.1 applies a clause to every match and counts each, so a lone DELETE of a target row two source rows match reports two rows where Databricks deletes and counts it once; the condition leaves one match to act. `source` must be a table, as only a table has a `rowid`, and a relation with a column of that name, among `columns`, hides it, so it is refused with the reason returned.
pub fn merge_first_match<'a>(
    ((target, target_name), (source, source_name)): ((&str, &str), (&str, &str)),
    columns: impl IntoIterator<Item = &'a str>,
    on: &str,
    log: &ProvenanceLog,
) -> Result<String, &'static str> {
    if columns
        .into_iter()
        .any(|column| column.eq_ignore_ascii_case("rowid"))
    {
        return Err(MERGE_FIRST_MATCH_ROWID_COLUMN);
    }
    log.building_block(MERGE_FIRST_MATCH);
    Ok(format!(
        "({target_name}.rowid, {source_name}.rowid) IN (SELECT {target_name}.rowid, \
         min({source_name}.rowid) FROM {target} JOIN {source} ON ({on}) GROUP BY {target_name}.rowid)"
    ))
}
