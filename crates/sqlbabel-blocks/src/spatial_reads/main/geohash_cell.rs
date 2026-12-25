//! `geohash_cell`: a geography geohash cell cut to its precision.

use crate::raises::main::raised::raised;

/// The cell's geohash, cut to `precision` characters; longer or malformed text raises.
pub fn geohash_cell(hash: &str, precision: &str) -> String {
    let guard = raised("Expected a lowercase geohash cell of at most ten characters");
    format!(
        "list_transform([{hash}],lambda h: CASE WHEN h IS NULL THEN NULL WHEN regexp_full_match(h,'[0-9bcdefghjkmnpqrstuvwxyz]{{1,20}}') AND least(len(h),{precision})<=10 THEN left(h,{precision}) ELSE CAST({guard} AS VARCHAR) END)[1]"
    )
}
