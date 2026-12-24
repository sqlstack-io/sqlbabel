//! `h3_uncompact_action`: the CASE arms that uncompact a checked list of H3 cells.

/// Uncompacting to `level` refuses a level above 15 or coarser than a cell, or more than two levels finer.
pub fn h3_uncompact_action(level: &str, mixed: &str, guard: &str) -> String {
    format!(
        "WHEN {level}>15 OR {level}<list_max(rs) THEN {mixed} WHEN {level}-list_min(rs)>2 THEN {guard} ELSE h3_uncompact_cells(xs,{level})"
    )
}
