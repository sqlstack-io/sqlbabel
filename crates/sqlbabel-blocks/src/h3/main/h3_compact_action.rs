//! `h3_compact_action`: the CASE arms that compact a checked list of H3 cells.

/// Compacting keeps a pair as given and refuses mixed resolutions or duplicates.
pub fn h3_compact_action(cells: &str, guard: &str) -> String {
    format!(
        "WHEN len(xs)=2 THEN xs WHEN list_min(rs)<>list_max(rs) OR len(xs)<>list_unique(xs) THEN {guard} ELSE {cells}"
    )
}
