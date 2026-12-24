//! `h3_ordered_json`: a JSON list of H3 cells, refused when a reader would see its order.

/// The JSON cell list `cells`, raising `order` when it holds more than one cell.
pub fn h3_ordered_json(cells: &str, order: &str) -> String {
    format!(
        "list_transform([{cells}],lambda cells: IF(json_array_length(cells)>1,{order},cells))[1]"
    )
}
