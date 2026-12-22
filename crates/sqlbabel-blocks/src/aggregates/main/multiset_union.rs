//! Multiset union of JSON arrays.

use crate::raises::main::raised::raised;

/// Each element occurs as often as in the input array that holds it most often.
pub fn multiset_union(value: &str, over: &str) -> String {
    let invalid = raised("ARRAY_UNION_AGG needs arrays of strings or integers");
    let bag = format!(
        "list_transform([{value}], lambda a: CASE WHEN a IS NULL THEN [] WHEN json_type(a) <> 'ARRAY' THEN {invalid} ELSE \
                 list_transform(list_filter(CAST(a AS JSON[]), lambda x: json_type(x) <> 'NULL'), lambda x: CASE \
                 WHEN json_type(x) = 'VARCHAR' THEN to_json(json_extract_string(x, '$')) \
                 WHEN json_type(x) IN ('BIGINT', 'UBIGINT') THEN x ELSE {invalid} END) END)[1]"
    );
    format!(
        "list_transform([coalesce(list({bag}){over}, [])], lambda bags: to_json(flatten(list_transform(\
                 list_distinct(flatten(bags)), lambda x: repeat([x], list_max(list_transform(bags, \
                 lambda bag: len(list_filter(bag, lambda y: y = x)))))))))[1]"
    )
}
