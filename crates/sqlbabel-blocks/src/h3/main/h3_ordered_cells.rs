//! `h3_ordered_cells`: compacted cells, refused when a reader would see their order.

/// Compacted cells whose order a reader would observe raise `order` unless one cell remains.
pub fn h3_ordered_cells(cells: &str, order: &str) -> String {
    format!("list_transform([{cells}],lambda cells: IF(len(cells)>1,{order},cells))[1]")
}
