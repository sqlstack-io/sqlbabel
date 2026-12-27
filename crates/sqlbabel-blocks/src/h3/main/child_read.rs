//! Count children or test membership without enumerating the hierarchy in DuckDB.
use crate::h3::main::h3_ancestor::h3_ancestor;
use crate::raises::main::raised::raised;
use crate::spatial::constants::{
    CELL_GUARD, CHILD_LEVELS_GUARD, LEVEL, PENTAGON_BASE, RESOLUTION_GUARD,
};
use crate::spatial::main::decoded::decoded;
use crate::spatial::main::valid::valid;

/// A missing target is the bare child list whose literal resolution exceeds fifteen.
pub fn child_read(source: &str, target: Option<&str>, member: Option<&str>) -> String {
    let invalid = raised(RESOLUTION_GUARD);
    let guard = raised(CHILD_LEVELS_GUARD);
    let body = if let Some(target) = target {
        let read = if let Some(id) = member {
            let check = decoded(id, &format!("{} AND {LEVEL} = {target}", valid()));
            format!("{check} AND {} = c", h3_ancestor(id, LEVEL))
        } else {
            let pentagon = format!("{PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]')");
            format!(
                "(CASE {target}-{LEVEL} WHEN 0 THEN 1 WHEN 1 THEN IF({pentagon},6,7) ELSE IF({pentagon},41,49) END)::DECIMAL(9,0)"
            )
        };
        format!(
            "CASE WHEN {target} NOT BETWEEN {LEVEL} AND 15 THEN {invalid} WHEN {target}-{LEVEL} > 2 THEN {guard} ELSE {read} END"
        )
    } else {
        format!("CAST({invalid} AS JSON)")
    };
    decoded(
        source,
        &format!(
            "CASE WHEN {} THEN {body} ELSE {} END",
            valid(),
            raised(CELL_GUARD)
        ),
    )
}
