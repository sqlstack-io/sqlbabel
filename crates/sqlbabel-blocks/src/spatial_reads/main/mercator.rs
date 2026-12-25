//! `mercator`: Web Mercator coordinates of a decoded point.

/// Web Mercator on the WGS84 semimajor axis. Keep integer inputs away from the polar cutoff.
pub fn mercator(reader: &str, explicit: bool, guard: &str) -> Option<String> {
    let srid = if explicit { "IN (0,4326)" } else { "= 4326" };
    let value = match reader {
        "ST_X" => "6378137 * radians(p[1][1])",
        "ST_Y" => "6378137 * asinh(tan(radians(p[1][2])))",
        "ST_SRID" | "IS_NULL" => "3857",
        _ => return None,
    };
    Some(format!(
        "CASE WHEN g['srid'] {srid} AND starts_with(w,'POINT(') AND abs(p[1][1]) <= 180 AND abs(p[1][2]) <= 85 THEN {value} ELSE {guard} END"
    ))
}
