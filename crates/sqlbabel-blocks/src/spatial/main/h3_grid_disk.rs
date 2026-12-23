//! `h3_grid_disk`: the H3 cells within a small grid distance of a checked cell.

use crate::spatial::main::h3_cells_json::h3_cells_json;

/// The cells within `radius` steps of `cell` as JSON, `invalid` raising for a negative
/// radius and `guard` for one beyond two.
pub fn h3_grid_disk(
    (cell, radius): (&str, &str),
    strings: bool,
    (invalid, guard): (&str, &str),
) -> String {
    let disk = h3_cells_json("h3_grid_disk(p[1]::BIGINT,p[2]::INTEGER)", strings);
    format!(
        "list_transform([[{cell},{radius}]],lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] <0 THEN {invalid} WHEN p[2] >2 THEN {guard} ELSE {disk} END)[1]"
    )
}
