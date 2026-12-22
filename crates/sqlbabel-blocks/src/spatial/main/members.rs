//! Flat shape members.

/// A flat collection contains no holes or nested collections, so each member ends at its last closing parenthesis.
pub fn members(wkt: &str) -> String {
    format!(
        r"regexp_extract_all({wkt}, '(POINT|LINESTRING)\([-0-9 ,]+\)|POLYGON\(\([-0-9 ,]+\)\)')"
    )
}
