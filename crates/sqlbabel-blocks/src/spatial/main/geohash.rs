//! Validate the whole hash before extracting a cell prefix.

use crate::spatial::constants::GEOHASH_DIGITS;

/// Bind the bits once and preserve the reader's null policy.
pub fn geohash(hash: &str, precision: u64, value: &str, (null, guard): (&str, &str)) -> String {
    format!(
        "list_transform([{hash}],lambda h: CASE WHEN h IS NULL THEN {null} WHEN regexp_full_match(h,'[0-9bcdefghjkmnpqrstuvwxyz]{{1,20}}') THEN list_transform([array_to_string(list_transform(string_split(left(h,{precision}),''),lambda c: lpad(bin(strpos('{GEOHASH_DIGITS}',c) - 1),5,'0')),'')],lambda bits: {value})[1] ELSE {guard} END)[1]"
    )
}
