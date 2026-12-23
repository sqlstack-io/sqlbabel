//! Serialize a checked point with an optional reference system.
use crate::raises::main::raised::raised;
/// EWKB sets the SRID flag in the type word and inserts the little-endian SRID before the coordinates.
pub fn point_bytes(sql: &str, extended: bool) -> String {
    let unsupported = raised("Expected a point for binary output");
    let value = if extended {
        "list_transform([lpad(hex(g['srid']),8,'0')],lambda h: unhex('0101000020' || substr(h,7,2) || substr(h,5,2) || substr(h,3,2) || substr(h,1,2) || substr(hex(g['wkt']::GEOMETRY::BLOB),11)))[1]"
    } else {
        "g['wkt']::GEOMETRY::BLOB"
    };
    format!(
        "list_transform([{sql}],lambda g: CASE WHEN g IS NULL THEN NULL WHEN starts_with(g['wkt'],'POINT(') THEN {value} ELSE {unsupported} END)[1]"
    )
}
