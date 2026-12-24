//! `h3_cell_list`: a JSON list of H3 cells, checked, then compacted or uncompacted.

/// The JSON text `text` as a bounded list of valid cells, `action` choosing the result.
pub fn h3_cell_list(text: &str, strings: bool, action: &str, guard: &str) -> String {
    let (ty, pattern) = if strings {
        ("VARCHAR", r#""[0-9a-f]{15}""#)
    } else {
        ("BIGINT", "[0-9]{18}")
    };
    format!(
        r"list_transform([{text}],lambda j: CASE WHEN j IS NULL THEN NULL WHEN NOT regexp_full_match(j,'\[ *{pattern}( *, *{pattern})* *\]') THEN {guard} ELSE list_transform([CAST(j::JSON AS {ty}[])],lambda xs: list_transform([list_transform(xs,lambda c: h3_get_resolution(c))],lambda rs: to_json(CASE WHEN len(xs)>64 OR NOT list_bool_and(list_transform(xs,lambda c: h3_is_valid_cell(c))) THEN {guard} {action} END))[1])[1] END)[1]"
    )
}
