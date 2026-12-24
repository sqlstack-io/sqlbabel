//! DuckDB maps of unique text keys as ClickHouse `Map`s of Nullable values, and the functions that read them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{list, node_kind, understood};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// Whether a node builds a DuckDB map, possibly in parentheses.
pub(crate) fn is_map(node: &Value) -> bool {
    match node_kind(node) {
        Some(("paren", payload)) => is_map(&payload["this"]),
        Some(("map", _)) => true,
        Some(("function", payload)) => matches!(
            payload["name"]
                .as_str()
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("map" | "map_from_entries" | "map_concat")
        ),
        _ => false,
    }
}

/// A non-NULL text literal, as a ClickHouse string literal.
pub(crate) fn text_key(node: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    let value = literal(node, log)?;
    if !matches!(value.constant, Some(Constant::Text(_))) {
        return Err(unsupported("map key"));
    }
    Ok(value.sql)
}

/// The key and value nodes of a map literal, `map(keys, values)` or `map_from_entries(rows)`.
fn map_pairs<'a>(node: &'a Value, name: &str) -> Result<Vec<(&'a Value, &'a Value)>, Refusal> {
    let items = |node: &'a Value| -> Result<&'a [Value], Refusal> {
        Ok(list(
            understood(&node["array"], "array", &["expressions"])?,
            "expressions",
        ))
    };
    if let Some(map) = node.get("map") {
        let fields = understood(map, "map", &["keys", "values"])?;
        if list(fields, "keys").len() != list(fields, "values").len() {
            return Err(unsupported("map"));
        }
        return Ok(list(fields, "keys")
            .iter()
            .zip(list(fields, "values"))
            .collect());
    }
    let call = understood(
        &node["function"],
        "function",
        &["name", "args", "set_quantifier"],
    )?;
    match (name, list(call, "args")) {
        ("map", [keys, values]) if items(keys)?.len() == items(values)?.len() => {
            Ok(items(keys)?.iter().zip(items(values)?).collect())
        }
        ("map_from_entries", [rows]) => {
            let mut pairs: Vec<(&Value, &Value)> = Vec::new();
            for row in items(rows)? {
                let tuple = understood(&row["tuple"], "tuple", &["expressions"])?;
                let [key, value] = list(tuple, "expressions") else {
                    return Err(unsupported("map entry"));
                };
                pairs.push((key, value));
            }
            Ok(pairs)
        }
        _ => Err(unsupported("map")),
    }
}

/// A DuckDB map of unique text keys over one scalar value type, as a ClickHouse Map of Nullable values.
pub(crate) fn map_value(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let Some(("paren", payload)) = node_kind(node) {
        return map_value(&payload["this"], input, log);
    }
    let name = node["function"]["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(name.as_str(), "map_concat") {
        let call = understood(
            &node["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        let [a, b] = list(call, "args") else {
            return Err(unsupported("map_concat"));
        };
        let (left, x) = map_value(a, input, log)?;
        let (right, y) = map_value(b, input, log)?;
        if x != y {
            return Err(unsupported("map_concat"));
        }
        return Ok((format!("mapUpdate({left}, {right})"), x));
    }
    let pairs = map_pairs(node, &name)?;
    let mut keys: Vec<String> = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let mut value_type: Option<DuckdbType> = None;
    for (key, value) in pairs {
        let key = text_key(key, log)?;
        let (sql, ty) = scalar(value, input, log)?;
        if keys.contains(&key)
            || matches!(ty, DuckdbType::List(_) | DuckdbType::Struct)
            || value_type.is_some_and(|t| t != ty)
        {
            return Err(unsupported("map"));
        }
        value_type = Some(ty);
        cells.push(format!("{key}, {}", typed(&sql, ty)?));
        keys.push(key);
    }
    let ty = value_type.ok_or_else(|| unsupported("empty map"))?;
    let cast = typed("x", ty)?;
    let inner = cast
        .strip_prefix("CAST(x AS ")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| unsupported("map"))?;
    Ok((
        format!("CAST(map({}) AS Map(String, {inner}))", cells.join(", ")),
        ty,
    ))
}

/// A probe value for a map: a non-NULL literal of the map's value type.
fn map_probe(
    node: &Value,
    ty: DuckdbType,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if matches!(literal(node, log)?.constant, Some(Constant::Null) | None) {
        return Err(unsupported("map probe"));
    }
    let (sql, probe) = scalar(node, input, log)?;
    if probe != ty {
        return Err(unsupported("map probe"));
    }
    Ok(sql)
}

/// A function reading a DuckDB map; NULL keys and probes refuse, as DuckDB answers them with NULL.
pub(crate) fn map_call(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let [map, rest @ ..] = args else {
        return Err(unsupported(name));
    };
    let (m, ty) = map_value(map, input, log)?;
    match (name, rest) {
        ("map_extract_value", [key]) => {
            let key = text_key(key, log)?;
            Ok((typed(&format!("{m}[{key}]"), ty)?, ty))
        }
        ("map_contains", [key]) => {
            let key = text_key(key, log)?;
            Ok((
                format!("toBool(mapContains({m}, {key}))"),
                DuckdbType::Boolean,
            ))
        }
        ("map_contains_value", [probe]) => {
            let probe = map_probe(probe, ty, input, log)?;
            Ok((
                format!("toBool(has(mapValues({m}), {probe}))"),
                DuckdbType::Boolean,
            ))
        }
        ("map_contains_entry", [key, probe]) => {
            let key = text_key(key, log)?;
            let probe = map_probe(probe, ty, input, log)?;
            Ok((
                format!("toBool(mapContains({m}, {key}) AND ifNull({m}[{key}] = {probe}, false))"),
                DuckdbType::Boolean,
            ))
        }
        ("cardinality", []) => Ok((
            format!("CAST(length({m}) AS Nullable(UInt64))"),
            DuckdbType::Unsigned { bits: 64 },
        )),
        _ => Err(unsupported(name)),
    }
}
