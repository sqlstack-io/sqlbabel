//! `map_keep`: MAP_PICK or MAP_DELETE over a list of text keys.

/// The entries of `map` whose key is (`pick`) or is not among `keys`; a NULL key matches none.
pub fn map_keep(map: &str, keys: &str, pick: bool) -> String {
    let keep = if pick { "" } else { "NOT " };
    format!(
        "list_transform([({map}, [{keys}])], lambda args: map_from_entries(list_filter(map_entries(args[1]), lambda pair: {keep}list_contains(args[2], pair['key']))))[1]"
    )
}
