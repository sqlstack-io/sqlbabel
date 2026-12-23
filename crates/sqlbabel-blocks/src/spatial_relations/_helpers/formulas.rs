//! Spherical and planar formulas of shape relations.

use crate::raises::main::raised::raised;
use crate::spatial::main::bounds::bounds;
use crate::spatial::main::coordinates::coordinates;
use crate::spatial::main::distance::distance;
use crate::spatial::main::valid_member::valid_member;
use sqlbabel_diagnostics::failures::constants::{INCOMPATIBLE_SRID, INVALID_AZIMUTH_ARGUMENT};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

/// Along the arc, tan(latitude) scales by cos(longitude - midpoint) / cos(half span). Guard near-ties, but compare meridians and the equator exactly.
fn contains(name: &str, unsupported: &str) -> String {
    let strict = matches!(name, "ST_CONTAINS" | "ST_WITHIN");
    let op = if strict { "<" } else { "<=" };
    let invert = if matches!(name, "ST_DISJOINT") {
        "NOT"
    } else {
        ""
    };
    let valid = valid_member();
    format!(
        "CASE WHEN NOT starts_with(w,'POLYGON(') OR NOT starts_with(z,'POINT(') OR NOT ({valid}) THEN {unsupported} ELSE \
        list_transform([least(p[1][1],p[3][1])],lambda west: list_transform([greatest(p[1][1],p[3][1])],lambda east: \
        list_transform([least(p[1][2],p[3][2])],lambda south: list_transform([greatest(p[1][2],p[3][2])],lambda north: \
        {invert} (CASE WHEN b[1] < west OR b[1] > east THEN FALSE WHEN b[1] IN (west,east) THEN NOT {strict} AND b[2] BETWEEN south AND north ELSE \
        list_transform([tan(radians(b[2])) * cos(radians(east-west)/2) / cos(radians(b[1]-(east+west)/2))],lambda y: \
        CASE WHEN b[2] <> 0 AND least(abs(y-tan(radians(south))),abs(y-tan(radians(north)))) < 1e-12 THEN {unsupported} \
        ELSE tan(radians(south)) {op} y AND y {op} tan(radians(north)) END)[1] END))[1])[1])[1])[1] END"
    )
}

pub(crate) fn spherical(name: &str, left: &str, right: &str) -> String {
    let unsupported = raised("Outside the supported spherical relation domain");
    let value = match name {
        "ST_DISTANCE" => {
            let d = distance("a", "b");
            format!("CASE WHEN len(p)=1 AND len(q)=1 THEN {d} ELSE {unsupported} END")
        }
        "ST_AZIMUTH" => {
            let wrong = raised(&tagged_message(
                INVALID_AZIMUTH_ARGUMENT,
                "Expected two points",
            ));
            format!(
                "CASE WHEN len(p)<>1 OR len(q)<>1 THEN {wrong} WHEN a=b THEN {unsupported} ELSE \
                atan2(sin(radians(b[1]-a[1])) * cos(radians(b[2])), cos(radians(a[2])) * sin(radians(b[2])) - sin(radians(a[2])) * cos(radians(b[2])) * cos(radians(b[1]-a[1]))) + IF(b[1]<a[1],2*pi(),0) END"
            )
        }
        _ => contains(name, &unsupported),
    };
    let p = coordinates("w");
    let q = coordinates("z");
    format!(
        "list_transform([({left})['wkt']],lambda w: list_transform([({right})['wkt']],lambda z: CASE WHEN w IS NULL OR z IS NULL THEN NULL ELSE \
        list_transform([{p}],lambda p: list_transform([{q}],lambda q: list_transform([p[1]],lambda a: list_transform([q[1]],lambda b: {value})[1])[1])[1])[1] END)[1])[1]"
    )
}

pub(crate) fn planar(name: &str, left: &str, right: &str) -> String {
    let mismatch = raised(&tagged_message(INCOMPATIBLE_SRID, "Incompatible SRID"));
    let guard = raised("Expected two distinct planar points");
    let value = match name {
        "ST_DISTANCE" => "sqrt(pow(greatest(0,a[1] - b[3],b[1] - a[3]),2) + pow(greatest(0,a[2] - b[4],b[2] - a[4]),2))".to_owned(),
        "ST_AZIMUTH" => format!("CASE WHEN a[1] = a[3] AND b[1] = b[3] AND a <> b THEN atan2(b[1] - a[1],b[2] - a[2]) + IF(b[1] < a[1],2*pi(),0) ELSE {guard} END"),
        "ST_CONTAINS" | "ST_WITHIN" => "CASE WHEN a[1] <> a[3] AND b[1] = b[3] THEN b[1] > a[1] AND b[1] < a[3] AND b[2] > a[2] AND b[2] < a[4] ELSE a[1] <= b[1] AND a[2] <= b[2] AND b[3] <= a[3] AND b[4] <= a[4] END".to_owned(),
        "ST_COVERS" | "ST_COVEREDBY" => "a[1] <= b[1] AND a[2] <= b[2] AND b[3] <= a[3] AND b[4] <= a[4]".to_owned(),
        _ => { let invert = match name { "ST_INTERSECTS" => "NOT", _ => "" };
            format!("{invert} (a[1] > b[3] OR b[1] > a[3] OR a[2] > b[4] OR b[2] > a[4])") }
    };
    let a = bounds("pair[1]['wkt']");
    let b = bounds("pair[2]['wkt']");
    format!(
        "list_transform([row({left},{right})], lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL WHEN pair[1]['srid'] <> pair[2]['srid'] THEN {mismatch} ELSE list_transform([{a}], lambda a: list_transform([{b}],lambda b: {value})[1])[1] END)[1]"
    )
}
