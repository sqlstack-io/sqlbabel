//! Scalar projections of bounded spatial operations.
use crate::spatial::main::bounds::bounds;
/// Integrate the two halves of the inner arc for equal-width boxes sharing an equatorial base.
pub fn overlay(reader: &str, name: &str, guard: &str) -> Option<String> {
    let value = match (reader, name) {
        ("IS_NULL", "ST_INTERSECTION") => "CASE WHEN overlap < 0 THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_DIFFERENCE") => "CASE WHEN b[1]<=a[1] AND b[3]>=a[3] THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_SYMDIFFERENCE") => "CASE WHEN a=b THEN NULL ELSE 1 END",
        ("IS_NULL", "ST_UNION") => "1",
        ("ST_XMIN", "ST_DIFFERENCE") => "a[1]",
        ("ST_AREA", "ST_UNION") => "2*area-common",
        ("ST_AREA", "ST_INTERSECTION") => "common",
        ("ST_AREA", "ST_DIFFERENCE") => "area-common",
        ("ST_AREA", "ST_SYMDIFFERENCE") => "2*(area-common)",
        _ => return None,
    };
    let a = bounds("pair[1]['wkt']");
    let b = bounds("pair[2]['wkt']");
    let measure = if matches!(reader, "ST_XMIN") {
        format!("CASE WHEN a[1]<b[1] THEN {value} ELSE {guard} END")
    } else if matches!(reader, "IS_NULL") {
        value.to_owned()
    } else {
        format!(
            "CASE WHEN a[3]-a[1]<>b[3]-b[1] OR overlap<=0 OR a=b THEN {guard} ELSE list_transform([radians(a[3]-a[1])/2],lambda halfspan: list_transform([tan(radians(a[4]))/cos(halfspan)],lambda k: list_transform([atan(tan(halfspan)*sin(radians(a[4])))],lambda edge: list_transform([2*edge],lambda area: list_transform([2*(edge-asin(sin(halfspan-radians(overlap)/2)*k/sqrt(1+k*k)))],lambda common: ({value}))[1])[1])[1])[1])[1] END"
        )
    };
    let scale = if matches!(reader, "ST_AREA") {
        " * pow(6371010,2)"
    } else {
        ""
    };
    Some(format!(
        "list_transform([{a}],lambda a: list_transform([{b}],lambda b: CASE WHEN a[2]=0 AND b[2]=0 AND a[4]=b[4] AND a[4]>0 THEN list_transform([least(a[3],b[3])-greatest(a[1],b[1])],lambda overlap: ({measure}){scale})[1] ELSE {guard} END)[1])[1]"
    ))
}
