//! `h3_polygon_cells`: the H3 cells of a small triangular or rectangular WKT polygon.

use crate::spatial::constants::H3_WKT_COORD as COORD;
use crate::spatial::main::h3_cells_json::h3_cells_json;

/// The cells whose centres lie in, or with `coverage` that overlap, the WKT polygon `wkt` at
/// `level`, as JSON. Only small, closed, well-shaped polygons reach DuckDB's fill; `allow` reads
/// a self-crossing rectangle as NULL, and `guard`, `invalid` and `overflow` raise otherwise.
pub fn h3_polygon_cells(
    (wkt, level): (&str, &str),
    (strings, coverage, allow): (bool, bool, bool),
    (guard, invalid, overflow): (&str, &str, &str),
) -> String {
    let fill = if coverage {
        format!("h3_polygon_wkt_to_cells_experimental(w,{level},'overlap')")
    } else {
        format!("h3_polygon_wkt_to_cells(w,{level})")
    };
    let cells = h3_cells_json(&fill, strings);
    let shape = "CASE WHEN len(v)=8 THEN (v[3]-v[1])*(v[6]-v[2])<>(v[5]-v[1])*(v[4]-v[2]) ELSE v[1]=v[7] AND v[3]=v[5] AND v[2]=v[4] AND v[6]=v[8] AND v[1]<>v[3] AND v[2]<>v[6] END";
    let crossed = "len(v)=10 AND v[1]=v[7] AND v[3]=v[5] AND v[2]=v[6] AND v[4]=v[8] AND v[1]<>v[3] AND v[2]<>v[4]";
    let bounds =
        "list_min(y)>= -80 AND list_max(y)<=80 AND list_min(x)>= -170 AND list_max(x)<=170";
    format!(
        r"list_transform([{wkt}],lambda w: CASE WHEN w IS NULL THEN NULL WHEN NOT regexp_full_match(w,'POLYGON\(\({COORD} {COORD}(,{COORD} {COORD}){{3,4}}\)\)') THEN {guard} ELSE
        list_transform([regexp_extract_all(w,'{COORD}')::DOUBLE[]],lambda v:
        list_transform([list_slice(v,1,-1,2)],lambda x: list_transform([list_slice(v,2,-1,2)],lambda y:
        CASE WHEN v[1]<>v[-2] OR v[2]<>v[-1] OR NOT ({bounds}) THEN {guard}
        WHEN {allow} AND {crossed} THEN NULL WHEN NOT ({shape}) THEN {guard}
        WHEN {level}>15 THEN {invalid}
        WHEN {level}=15 AND len(v)=10 AND abs(v[1]-v[3]) BETWEEN 10 AND 30 AND abs(v[2]-v[6]) BETWEEN 10 AND 30 THEN {overflow}
        WHEN {level}>9 OR list_max(x)-list_min(x)>0.001 OR list_max(y)-list_min(y)>0.001 THEN {guard}
        ELSE {cells} END)[1])[1])[1] END)[1]"
    )
}
