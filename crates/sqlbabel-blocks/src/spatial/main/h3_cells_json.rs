//! `h3_cells_json`: a DuckDB list of H3 cells as JSON, integers or lowercase hex strings.

/// The cell list `list` as JSON text, each cell a hex string when `strings`.
pub fn h3_cells_json(list: &str, strings: bool) -> String {
    if strings {
        format!("to_json(list_transform({list},lambda i: lower(hex(i))))")
    } else {
        format!("to_json({list})")
    }
}
