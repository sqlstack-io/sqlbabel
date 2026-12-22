//! Construct a point over bounded integral coordinates.
use crate::spatial::main::outside_shape_domain::outside_shape_domain;
pub fn make_point(x: &str, y: &str, geographic: bool) -> String {
    let unsupported = outside_shape_domain(geographic);
    let (domain, srid) = if geographic {
        (
            "list_bool_and(list_transform([pt[1],pt[2]],lambda n: abs(n) < 81 AND n = trunc(n) AND (n <> 0 OR NOT signbit(n))))",
            4326,
        )
    } else {
        (
            "pt[1] = trunc(pt[1]) AND pt[2] = trunc(pt[2]) AND abs(pt[1]) < 1e12 AND abs(pt[2]) < 1e12",
            0,
        )
    };
    format!(
        "list_transform([row({x},{y})],lambda pt: CASE WHEN pt[1] IS NULL OR pt[2] IS NULL THEN NULL WHEN {domain} THEN struct_pack(wkt := 'POINT(' || pt[1]::BIGINT || ' ' || pt[2]::BIGINT || ')', srid := {srid}) ELSE {unsupported} END)[1]"
    )
}
