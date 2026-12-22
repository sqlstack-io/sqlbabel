//! Measurements along shorter great-circle arcs.

use crate::spatial::main::coordinates::coordinates;
use crate::spatial::main::distance::distance;
use crate::spatial::main::valid_member::valid_member;

use crate::raises::main::raised::raised;
/// Integrate each horizontal great-circle edge against the equator. Meridian edges contribute zero.
fn surface(name: &str, unsupported: &str) -> String {
    let valid = valid_member();
    let (shape, measure) = match name {
        "ST_AREA" => ("POLYGON(", "abs(list_sum(list_transform(range(1,len(p)),lambda i: atan(tan(radians(p[i+1][1]-p[i][1])/2)*sin(radians(p[i][2])))))) * 2 * pow(6371010,2)".to_owned()),
        _ => {
            let shape = if matches!(name, "ST_LENGTH") { "LINESTRING(" } else { "POLYGON(" };
            let edge = distance("p[i]", "p[i+1]");
            (shape, format!("list_sum(list_transform(range(1,len(p)),lambda i: {edge}))"))
        }
    };
    format!(
        "CASE WHEN NOT ({valid}) THEN {unsupported} WHEN starts_with(w,'{shape}') THEN {measure} ELSE 0 END"
    )
}

/// A two-vertex arc with equal endpoint latitudes reaches its other latitude extreme halfway along it.
fn extent(name: &str, unsupported: &str) -> String {
    let (op, limit) = match name {
        "ST_XMIN" | "ST_YMIN" => ("least", -180),
        _ => ("greatest", 180),
    };
    let (axis, value) = match name {
        "ST_XMIN" | "ST_XMAX" => (1, format!("IF(dx > 180, {limit}, {op}(p[1][1],p[2][1]))")),
        _ => (
            2,
            format!(
                "CASE WHEN p[1][2] = p[2][2] THEN {op}(p[1][2],degrees(atan(tan(radians(p[1][2]))/cos(radians(least(dx,360-dx))/2)))) ELSE {unsupported} END"
            ),
        ),
    };
    format!(
        "CASE WHEN starts_with(w,'POINT(') THEN p[1][{axis}] WHEN len(p) = 2 THEN list_transform([abs(p[1][1]-p[2][1])],lambda dx: CASE WHEN dx = 180 THEN {unsupported} ELSE {value} END)[1] ELSE {unsupported} END"
    )
}

pub fn spherical_measure(name: &str, sql: &str) -> String {
    let points = coordinates("w");
    let unsupported = raised("Outside the supported spherical measurement domain");
    let value = match name {
        "ST_AREA" | "ST_LENGTH" | "ST_PERIMETER" => surface(name, &unsupported),
        _ => extent(name, &unsupported),
    };
    format!(
        "list_transform([({sql})['wkt']],lambda w: CASE WHEN w IS NULL THEN NULL ELSE list_transform([{points}],lambda p: ({value})::DOUBLE)[1] END)[1]"
    )
}
