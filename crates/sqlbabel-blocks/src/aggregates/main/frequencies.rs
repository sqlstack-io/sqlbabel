//! The guarded DuckDB histogram shared by the reader and the writer.

use crate::raises::main::raised::raised;

/// Count exactly while the sketch fits and the requested ranks are unambiguous.
pub fn frequencies(value: &str, over: &str, k: u64, capacity: u64) -> String {
    let overflow = raised("Top-k input exceeds the proven counter capacity");
    let tied = raised("Top-k frequencies tie within the requested ranks");
    let large = raised("Top-k values exceed the supported output size");
    let boundary = k + 1;
    format!(
        "list_transform([list_reverse_sort(list_transform(coalesce(map_entries(histogram({value}){over}),[]), \
         lambda e: row(e['value'],e['key'])))], lambda entries: CASE \
         WHEN len(entries) > {capacity} THEN {overflow} \
         WHEN list_unique(list_transform(entries[:{boundary}], lambda e: e[1])) < least(len(entries),{boundary}) THEN {tied} \
         WHEN list_max(list_transform(entries[:{k}], lambda e: octet_length(encode(CAST(e[2] AS VARCHAR))))) > 65536 THEN {large} \
         ELSE to_json(list_transform(entries[:{k}], lambda e: json_array(e[2],e[1]))) END)[1]"
    )
}
