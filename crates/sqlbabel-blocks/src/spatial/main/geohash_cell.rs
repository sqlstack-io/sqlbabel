//! A geography geohash cell and whether it contains a literal point.

use crate::raises::main::raised::raised;
use crate::spatial::constants::GEOHASH_DIGITS;
use crate::spatial::main::geohash_axis::geohash_axis;

/// The cell's geohash, cut to `precision` characters; longer or malformed text raises.
pub fn geohash_cell(hash: &str, precision: &str) -> String {
    let guard = raised("Expected a lowercase geohash cell of at most ten characters");
    format!(
        "list_transform([{hash}],lambda h: CASE WHEN h IS NULL THEN NULL WHEN regexp_full_match(h,'[0-9bcdefghjkmnpqrstuvwxyz]{{1,20}}') AND least(len(h),{precision})<=10 THEN left(h,{precision}) ELSE CAST({guard} AS VARCHAR) END)[1]"
    )
}

/// Exclude the strip between each horizontal edge's endpoint latitude and its midpoint extreme.
pub fn cell_contains(cell: &str, x: &str, y: &str) -> String {
    let bounds = [(1, 360, "0"), (1, 360, "1"), (2, 180, "0"), (2, 180, "1")]
        .map(|(start, span, offset)| geohash_axis(start, span, offset))
        .join(",");
    let guard = raised("Geohash point near a cell edge or pole");
    format!(
        "list_transform([{cell}],lambda h: CASE WHEN h IS NULL THEN NULL ELSE \
         list_transform([array_to_string(list_transform(string_split(h,''),lambda c: lpad(bin(strpos('{GEOHASH_DIGITS}',c)-1),5,'0')),'')],lambda bits: \
         list_transform([[{bounds}]],lambda b: CASE WHEN b[3]<=-90 OR b[4]>=90 THEN {guard} \
         WHEN {x}<b[1]-1e-8 OR {x}>b[2]+1e-8 THEN FALSE WHEN {x}<=b[1]+1e-8 OR {x}>=b[2]-1e-8 THEN {guard} ELSE \
         list_transform([cos(radians(b[2]-b[1])/2)],lambda c: CASE \
         WHEN {y} BETWEEN greatest(b[3],degrees(atan(tan(radians(b[3]))/c)))+1e-8 AND least(b[4],degrees(atan(tan(radians(b[4]))/c)))-1e-8 THEN TRUE \
         WHEN {y}<least(b[3],degrees(atan(tan(radians(b[3]))/c)))-1e-8 OR {y}>greatest(b[4],degrees(atan(tan(radians(b[4]))/c)))+1e-8 THEN FALSE \
         ELSE {guard} END)[1] END)[1])[1] END)[1]"
    )
}
