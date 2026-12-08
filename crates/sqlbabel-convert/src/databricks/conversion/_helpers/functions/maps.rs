//! Maps: the `map(...)` constructor and the map functions, raising where Databricks rejects a NULL or repeated key.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::expressions::operators::{as_type, common_type};
use crate::databricks::conversion::_helpers::functions::arrays::{captured, element, known};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::structs::{rendered_fields, struct_type};
use crate::databricks::conversion::constants::{
    LAMBDA_ELEMENT, MAP_DUPLICATE_KEY_ERROR, MAP_LENGTH_ERROR, MAP_NULL_KEY_ERROR,
    STR_TO_MAP_ENTRY, STR_TO_MAP_KEY, STR_TO_MAP_METACHARACTERS,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};

/// The rewrite of the map function `name`, `None` when no rewrite handles it.
pub(crate) fn map_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "MAP" => construct,
        "MAP_KEYS" => |values| part(values, "map_keys", true),
        "MAP_VALUES" => |values| part(values, "map_values", false),
        "MAP_ENTRIES" => entries,
        "MAP_CONCAT" => concat,
        "MAP_FROM_ARRAYS" => from_arrays,
        "MAP_FROM_ENTRIES" => from_entries,
        "MAP_CONTAINS_KEY" => contains_key,
        "STR_TO_MAP" => str_to_map,
        _ => return None,
    };
    Some(rewrite)
}

/// The key and value types of a map argument, `None` for any other argument or a map of VOID.
pub(crate) fn entry_types(value: &Emitted) -> Option<(Element, Element)> {
    match value.data_type {
        DatabricksType::Map(key, entry) => Some((known(key)?, entry)),
        _ => None,
    }
}

/// `keys` checked as Databricks checks a new map's keys: a NULL or a repeated key raises, otherwise `map` is built.
pub(crate) fn checked_keys(keys: &str, map: &str, data_type: DatabricksType) -> String {
    format!(
        "(CASE WHEN list_position({keys}, NULL) IS NOT NULL \
         THEN CAST(error('{ARGUMENT_REJECTED}: {MAP_NULL_KEY_ERROR}') AS {name}) \
         WHEN len(list_distinct({keys})) < len({keys}) \
         THEN CAST(error('{ARGUMENT_REJECTED}: {MAP_DUPLICATE_KEY_ERROR}') AS {name}) ELSE {map} END)",
        name = data_type.duckdb_name()
    )
}

/// `map(k1, v1, ...)`: keys of one type that is neither VOID nor a float, values of one type; `map()` is empty.
fn construct(values: &[Emitted]) -> Option<Emitted> {
    if values.is_empty() {
        return Some(typed(
            "MAP()".to_owned(),
            DatabricksType::Map(Element::Null, Element::Null),
        ));
    }
    if !values.len().is_multiple_of(2) {
        return None;
    }
    let keys: Vec<Emitted> = values.iter().step_by(2).cloned().collect();
    let entries: Vec<Emitted> = values.iter().skip(1).step_by(2).cloned().collect();
    let key = known(Element::of(common_type(&keys)?)?).filter(|key| !key.is_uncompared())?;
    let entry = Element::of(common_type(&entries)?)?;
    let listed = |items: &[Emitted], element: Element| {
        let items: Vec<String> = items
            .iter()
            .map(|item| as_type(item, element.scalar()))
            .collect();
        format!("[{}]", items.join(", "))
    };
    let (keys, entries) = (listed(&keys, key), listed(&entries, entry));
    let data_type = DatabricksType::Map(key, entry);
    Some(typed(
        checked_keys(&keys, &format!("map({keys}, {entries})"), data_type),
        data_type,
    ))
}

/// `MAP_KEYS` or `MAP_VALUES`: the keys or values in insertion order, NULL for a NULL map.
fn part(values: &[Emitted], function: &str, keys: bool) -> Option<Emitted> {
    let [map] = values else { return None };
    let (key, entry) = entry_types(map)?;
    let element = match keys {
        true => key,
        false => entry,
    };
    Some(typed(
        format!("{function}({})", map.sql),
        DatabricksType::Array(element),
    ))
}

/// `MAP_ENTRIES(m)`: an array of `key`, `value` structs in insertion order, NULL for a NULL map; keys and values must be types a struct field is written as Databricks writes them.
fn entries(values: &[Emitted]) -> Option<Emitted> {
    let [map] = values else { return None };
    let (key, entry) = entry_types(map)?;
    let fields = [
        ("key".to_owned(), key.scalar()),
        ("value".to_owned(), entry.scalar()),
    ];
    let DatabricksType::Struct(fields) = struct_type(&fields) else {
        return None;
    };
    rendered_fields(fields).then(|| {
        typed(
            format!("map_entries({})", map.sql),
            DatabricksType::Array(Element::Struct(fields)),
        )
    })
}

/// `MAP_CONCAT(a, b, ...)` of one map type: NULL if any is NULL, raising on a key two of them hold.
fn concat(values: &[Emitted]) -> Option<Emitted> {
    let (first, rest) = values.split_first()?;
    entry_types(first)?;
    if rest.is_empty() || rest.iter().any(|map| map.data_type != first.data_type) {
        return None;
    }
    let maps: Vec<&str> = values.iter().map(|map| map.sql.as_str()).collect();
    let nulls: Vec<String> = maps.iter().map(|map| format!("{map} IS NULL")).collect();
    let keys: Vec<String> = maps.iter().map(|map| format!("map_keys({map})")).collect();
    let all = format!("list_concat({})", keys.join(", "));
    Some(typed(
        format!(
            "(CASE WHEN {} THEN NULL WHEN len(list_distinct({all})) < len({all}) \
             THEN CAST(error('{ARGUMENT_REJECTED}: {MAP_DUPLICATE_KEY_ERROR}') AS {name}) \
             ELSE map_concat({}) END)",
            nulls.join(" OR "),
            maps.join(", "),
            name = first.data_type.duckdb_name()
        ),
        first.data_type,
    ))
}

/// `MAP_FROM_ARRAYS(k, v)`: NULL if either is NULL, raising for arrays of different lengths or a NULL or repeated key.
fn from_arrays(values: &[Emitted]) -> Option<Emitted> {
    let [keys, entries] = values else { return None };
    let key = known(element(keys)?).filter(|key| !key.is_uncompared())?;
    let entry = element(entries)?;
    let data_type = DatabricksType::Map(key, entry);
    let (k, v) = (&keys.sql, &entries.sql);
    Some(typed(
        format!(
            "(CASE WHEN {k} IS NULL OR {v} IS NULL THEN NULL WHEN len({k}) <> len({v}) \
             THEN CAST(error('{ARGUMENT_REJECTED}: {MAP_LENGTH_ERROR}') AS {name}) ELSE {} END)",
            checked_keys(k, &format!("map({k}, {v})"), data_type),
            name = data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// `MAP_FROM_ENTRIES(a)` of an array of two-field structs, the first the key: NULL if `a` or any entry is NULL, raising for a NULL or repeated key.
fn from_entries(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    let DatabricksType::Array(Element::Struct([key_field, value_field])) = array.data_type else {
        return None;
    };
    let key = known(Element::of(key_field.data_type)?).filter(|key| !key.is_uncompared())?;
    let entry = Element::of(value_field.data_type)?;
    let x = &array.sql;
    if captured(x) {
        return None;
    }
    let part = |field: &str| {
        format!(
            "list_transform({x}, lambda {LAMBDA_ELEMENT}: struct_extract({LAMBDA_ELEMENT}, {}))",
            quoted_text(field)
        )
    };
    let (keys, entries) = (part(key_field.name), part(value_field.name));
    let data_type = DatabricksType::Map(key, entry);
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL OR list_position({x}, NULL) IS NOT NULL THEN NULL ELSE {} END)",
            checked_keys(&keys, &format!("map({keys}, {entries})"), data_type)
        ),
        data_type,
    ))
}

/// `MAP_CONTAINS_KEY(m, k)` of a key of the map's key type: NULL for a NULL map or key.
fn contains_key(values: &[Emitted]) -> Option<Emitted> {
    let [map, key] = values else { return None };
    let (key_type, _) = entry_types(map)?;
    if key.data_type != key_type.scalar() && key.data_type != DatabricksType::Null {
        return None;
    }
    Some(typed(
        format!(
            "(CASE WHEN {m} IS NULL OR {k} IS NULL THEN NULL ELSE list_contains(map_keys({m}), {k}) END)",
            m = map.sql,
            k = key.sql
        ),
        DatabricksType::Boolean,
    ))
}

/// `STR_TO_MAP(s[, pairs, pair])` with constant delimiters free of regular-expression syntax, `,` and `:` by default: each part a key, the text after its first `pair` its value or NULL; a repeated key raises.
fn str_to_map(values: &[Emitted]) -> Option<Emitted> {
    let (text, delimiters) = values.split_first()?;
    if text.data_type != DatabricksType::String || captured(&text.sql) {
        return None;
    }
    let delimiter = |index: usize, default: &str| match delimiters.get(index) {
        None => Some(default.to_owned()),
        Some(Emitted {
            literal: Some(Literal::Text(delimiter)),
            ..
        }) if !delimiter.is_empty() && !delimiter.contains(STR_TO_MAP_METACHARACTERS) => {
            Some(delimiter.clone())
        }
        Some(_) => None,
    };
    let (entry, pair) = match delimiters {
        [] | [_] | [_, _] => (
            delimiter(0, STR_TO_MAP_ENTRY)?,
            delimiter(1, STR_TO_MAP_KEY)?,
        ),
        _ => return None,
    };
    let (e, quote) = (LAMBDA_ELEMENT, |text: &str| {
        format!("'{}'", text.replace('\'', "''"))
    });
    let (entry, pair) = (quote(&entry), quote(&pair));
    let parts = format!("string_split({}, {entry})", text.sql);
    let at = format!("strpos({e}, {pair})");
    let keys = format!(
        "list_transform({parts}, lambda {e}: CASE WHEN {at} = 0 THEN {e} ELSE left({e}, {at} - 1) END)"
    );
    let entries = format!(
        "list_transform({parts}, lambda {e}: CASE WHEN {at} = 0 THEN NULL ELSE substr({e}, {at} + length({pair})) END)"
    );
    let data_type = DatabricksType::Map(Element::String, Element::String);
    Some(typed(
        format!(
            "(CASE WHEN {} IS NULL THEN NULL ELSE {} END)",
            text.sql,
            checked_keys(&keys, &format!("map({keys}, {entries})"), data_type)
        ),
        data_type,
    ))
}
