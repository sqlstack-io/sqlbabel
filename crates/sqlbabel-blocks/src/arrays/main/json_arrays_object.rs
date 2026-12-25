//! ARRAYS_TO_OBJECT on JSON arrays.

/// Pair before removing missing keys so subsequent values keep their original positions; `raises` are the unequal-length, non-text-key and non-array raises.
pub fn json_arrays_object(
    (keys, values): (&str, &str),
    (unequal, invalid, unsupported): (&str, &str, &str),
) -> String {
    format!(
        "list_transform([[{keys},{values}]],lambda a: CASE WHEN list_count(a)<2 THEN NULL \
        WHEN json_type(a[1])<>'ARRAY' OR json_type(a[2])<>'ARRAY' THEN {unsupported} \
        WHEN json_array_length(a[1])<>json_array_length(a[2]) THEN {unequal} ELSE \
        list_transform([list_filter(list_zip(json_extract(a[1],'$[*]'),json_extract(a[2],'$[*]')),lambda p: json_type(p[1])<>'NULL')],lambda pairs: \
        to_json(map_from_entries(list_transform(pairs,lambda p: (CASE WHEN json_type(p[1])='VARCHAR' THEN json_extract_string(p[1],'$') ELSE {invalid} END,p[2])))))[1] END)[1]"
    )
}
