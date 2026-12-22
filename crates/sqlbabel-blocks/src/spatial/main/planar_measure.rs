//! Measurements of a planar shape.

use crate::spatial::main::coordinates::coordinates;
use crate::spatial::main::members::members;
use crate::spatial::main::valid_member::valid_member;

use crate::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::{INVALID_X_ARGUMENT, INVALID_Y_ARGUMENT};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
pub fn planar_measure(name: &str, sql: &str) -> String {
    let unsupported = raised("Outside the supported planar geometry domain");
    let value = match name {
        "ST_X" | "ST_Y" => {
            let (axis, code) = match name { "ST_X" => (1, INVALID_X_ARGUMENT), _ => (2, INVALID_Y_ARGUMENT) };
            let unsupported = raised(&tagged_message(code, "Not a point"));
            format!("CASE WHEN starts_with(w, 'POINT(') THEN p[1][{axis}] ELSE {unsupported} END")
        }
        "ST_XMIN" | "ST_YMIN" | "ST_XMAX" | "ST_YMAX" => {
            let axis = match name { "ST_XMIN" | "ST_XMAX" => 1, _ => 2 };
            let op = match name { "ST_XMIN" | "ST_YMIN" => "min", _ => "max" };
            format!("list_{op}(list_transform(p, lambda v: v[{axis}]))")
        }
        "ST_AREA" => "CASE WHEN starts_with(w,'POLYGON(') THEN abs(list_sum(list_transform(range(1,len(p)), lambda i: p[i][1] * p[i+1][2] - p[i][2] * p[i+1][1])))/2 ELSE 0 END".to_owned(),
        _ => {
            let shape = match name { "ST_LENGTH" => "LINESTRING(", _ => "POLYGON(" };
            format!("CASE WHEN starts_with(w,'{shape}') THEN list_sum(list_transform(range(1,len(p)), lambda i: list_distance(p[i]::DOUBLE[],p[i+1]::DOUBLE[]))) ELSE 0 END")
        }
    };
    let points = coordinates("w");
    let read = format!("list_transform([{points}], lambda p: CAST(({value}) AS DOUBLE))[1]");
    match name {
        "ST_AREA" | "ST_LENGTH" | "ST_PERIMETER" => format!(
            "list_sum(list_transform({}, lambda w: CASE WHEN {} THEN {read} ELSE {unsupported} END))",
            members(&format!("({sql})['wkt']")),
            valid_member()
        ),
        _ => format!(
            "list_transform([({sql})['wkt']], lambda w: CASE WHEN w IS NULL THEN NULL ELSE {read} END)[1]"
        ),
    }
}
