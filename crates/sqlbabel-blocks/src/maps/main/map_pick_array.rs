//! `map_pick_array`: MAP_PICK with one ARRAY of keys.

use crate::raises::main::raised::raised;

/// The entries of `map` whose key the JSON `array` holds, raising unless it is an array of strings.
pub fn map_pick_array(map: &str, array: &str) -> String {
    let error = raised("MAP_PICK requires an array of text keys");
    format!(
        "list_transform([({map}, {array})], lambda args: CASE WHEN args[2] IS NULL \
        OR json_type(args[2]) <> 'ARRAY' OR len(list_filter(json_extract(args[2], '$[*]'), \
        lambda k: json_type(k) <> 'VARCHAR')) > 0 THEN CAST({error} AS MAP(VARCHAR, DECIMAL(38,0))) \
        ELSE map_from_entries(list_filter(map_entries(args[1]), lambda pair: \
        list_contains(json_extract_string(args[2], '$[*]'), pair['key']))) END)[1]"
    )
}
