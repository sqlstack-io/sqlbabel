//! Scalar projections of bounded spatial operations.
use crate::spatial::main::bounds::bounds;
/// Snowflake's round joins use eight chords per quadrant. Only a single segment has two semicircular caps.
pub fn buffer(radius: i32, guard: &str) -> String {
    if radius <= 0 {
        let rectangle = bounds("w");
        let inset = -2 * i64::from(radius);
        return format!(
            "list_transform([{rectangle}], lambda box: CASE WHEN least(box[3] - box[1], box[4] - box[2]) > {inset} THEN (box[3] - box[1] - {inset}) * (box[4] - box[2] - {inset}) ELSE {guard} END)[1]"
        );
    }
    format!(
        "16 * sin(pi()/16) * pow({radius},2) + CASE WHEN starts_with(w,'POINT(') THEN 0 WHEN starts_with(w,'LINESTRING(') AND len(p)=2 AND p[1]<>p[2] THEN 2.0 * {radius} * list_distance(p[1]::DOUBLE[],p[2]::DOUBLE[]) ELSE {guard} END"
    )
}
