//! `case_name_cell`: one name-column cell of the rows an effect statement returned, written with the case's own names.

/// `cell` with each whole dot-separated part that `names` maps, the whole cell included, written as its case name; other text is unchanged.
pub fn case_name_cell(cell: &str, names: &[(&str, &str)]) -> String {
    cell.split('.')
        .map(|part| {
            names
                .iter()
                .find(|(run, _)| *run == part)
                .map_or(part, |(_, case)| case)
        })
        .collect::<Vec<&str>>()
        .join(".")
}
