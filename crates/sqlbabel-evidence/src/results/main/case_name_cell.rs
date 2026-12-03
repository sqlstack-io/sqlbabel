//! `case_name_cell`: one name-column cell of the rows an effect statement returned, written with the case's own names.

/// `cell` with each whole dot-separated part that `names` maps, the whole cell included, written as its case name; other text is unchanged.
pub fn case_name_cell(cell: &str, names: &[(&str, &str)]) -> String {
    cell.split('.')
        .map(|part| case_name_part(part, names))
        .collect::<Vec<&str>>()
        .join(".")
}

/// `part` written as the case name `names` maps it to, or unchanged where it maps none.
fn case_name_part<'a>(part: &'a str, names: &'a [(&'a str, &'a str)]) -> &'a str {
    names
        .iter()
        .find(|(run, _)| *run == part)
        .map_or(part, |(_, case)| case)
}
