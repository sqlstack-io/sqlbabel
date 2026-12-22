//! Validity of a single shape.

use crate::spatial::main::coordinates::coordinates;

use crate::raises::main::raised::raised;
pub fn valid_member() -> String {
    let unsupported = raised("Outside the supported planar geometry domain");
    let points = coordinates("w");
    format!(
        "list_transform([{points}], lambda p: CASE \
         WHEN starts_with(w, 'POINT(') THEN TRUE \
         WHEN starts_with(w, 'LINESTRING(') THEN CASE WHEN len(list_distinct(p)) > 1 THEN TRUE ELSE {unsupported} END \
         WHEN p[1] <> p[-1] THEN {unsupported} ELSE \
         list_transform([list_transform(range(1,len(p)), lambda i: sign(\
         (p[i+1][1] - p[i][1])*(p[i % (len(p)-1)+2][2] - p[i][2]) - \
         (p[i+1][2] - p[i][2])*(p[i % (len(p)-1)+2][1] - p[i][1])))], lambda turns: \
         CASE WHEN list_contains(turns, 0) THEN {unsupported} ELSE list_sum(turns) <> 0 END)[1] END)[1]"
    )
}
