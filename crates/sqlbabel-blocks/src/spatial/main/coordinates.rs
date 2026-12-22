//! Coordinates of a canonical shape.

/// Parse the integer coordinates of one normalized point, line or ring.
pub fn coordinates(wkt: &str) -> String {
    format!(
        r"list_transform(regexp_extract_all({wkt}, '-?[0-9]+ -?[0-9]+'), lambda xy: string_split(xy, ' ')::HUGEINT[])"
    )
}
