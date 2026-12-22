//! Scalar projections of bounded spatial operations.
use crate::spatial::main::bounds::bounds;
pub fn centre_or_box(reader: &str, name: &str, spherical: bool, guard: &str) -> Option<String> {
    let point = match reader {
        "ST_X" => "p[1][1]",
        "ST_Y" => "p[1][2]",
        "ST_SRID" | "IS_NULL" => "g['srid']",
        _ => "0",
    };
    if spherical {
        if !matches!((name, reader), (_, "IS_NULL") | ("ST_ENVELOPE", "ST_X")) {
            return None;
        }
        return Some(format!(
            "CASE WHEN starts_with(w,'POINT(') THEN {point} ELSE {guard} END"
        ));
    }
    if matches!(name, "ST_CENTROID") {
        let axis = match reader {
            "ST_X" => 1,
            "ST_Y" => 2,
            "IS_NULL" | "ST_SRID" => 0,
            _ => return None,
        };
        let value = if axis == 0 {
            point.to_owned()
        } else {
            format!("(p[1][{axis}]+p[if(len(p)=2,2,3)][{axis}])/2")
        };
        let rectangle = bounds("w");
        return Some(format!(
            "CASE WHEN starts_with(w,'POINT(') THEN {point} WHEN starts_with(w,'LINESTRING(') AND len(p)=2 AND p[1]<>p[2] THEN {value} WHEN starts_with(w,'POLYGON(') AND {rectangle} IS NOT NULL THEN {value} ELSE {guard} END"
        ));
    }
    let value = match reader {
        "ST_XMIN" => "list_min(x)",
        "ST_XMAX" => "list_max(x)",
        "ST_YMIN" => "list_min(y)",
        "ST_YMAX" => "list_max(y)",
        "ST_AREA" => "(list_max(x)-list_min(x)) * (list_max(y)-list_min(y))",
        "ST_SRID" | "IS_NULL" => point,
        _ => return None,
    };
    Some(format!(
        "list_transform([list_transform(p,lambda v: v[1])],lambda x: list_transform([list_transform(p,lambda v: v[2])],lambda y: {value})[1])[1]"
    ))
}
