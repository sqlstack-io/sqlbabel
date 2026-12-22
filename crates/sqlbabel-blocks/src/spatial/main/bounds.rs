//! Bounding coordinates of a point or rectangle.
use crate::raises::main::raised::raised;
use crate::spatial::main::coordinates::coordinates;
/// Only axis-aligned rectangles in cyclic vertex order may use bounding-box predicates.
pub fn bounds(wkt: &str) -> String {
    let points = coordinates(wkt);
    let unsupported = raised("Expected a planar point or axis-aligned rectangle");
    format!(
        "list_transform([{points}], lambda p: CASE WHEN starts_with({wkt},'POINT(') OR (starts_with({wkt},'POLYGON(') AND len(p) = 5 AND p[1] = p[5] AND len(list_distinct(p)) = 4 AND \
        len(list_distinct(list_transform(p,lambda v: v[1]))) = 2 AND len(list_distinct(list_transform(p,lambda v: v[2]))) = 2 AND \
        list_bool_and(list_transform([1,2,3,4],lambda i: p[i][1] = p[i+1][1] OR p[i][2] = p[i+1][2]))) \
        THEN [least(p[1][1],p[-3][1]),least(p[1][2],p[-3][2]),greatest(p[1][1],p[-3][1]),greatest(p[1][2],p[-3][2])] ELSE {unsupported} END)[1]"
    )
}
