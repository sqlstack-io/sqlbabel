//! Preserve insertion order when projecting maps with literal keys.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    expression, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::map_cat::map_cat;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, outside, understood};
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType, Element};

fn invalid() -> Refusal {
    outside(
        "map",
        "ordered map projection requires unique literal text keys and integer values".to_owned(),
    )
}

fn items(node: &Value) -> Result<&[Value], Refusal> {
    Ok(list(
        understood(&node["array"], "array", &["expressions"])?,
        "expressions",
    ))
}

fn entries(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<(String, String)>, Refusal> {
    let pairs: Vec<(&Value, &Value)> = if let Some(map) = node.get("map") {
        let fields = understood(map, "map", &["keys", "values"])?;
        list(fields, "keys")
            .iter()
            .zip(list(fields, "values"))
            .collect()
    } else {
        match scalar(&node["function"])? {
            (name, [keys, values])
                if matches!(name.as_str(), "map") && items(keys)?.len() == items(values)?.len() =>
            {
                items(keys)?.iter().zip(items(values)?).collect()
            }
            (name, [rows]) if matches!(name.as_str(), "map_from_entries") => items(rows)?
                .iter()
                .map(|row| {
                    let fields = understood(&row["tuple"], "tuple", &["expressions"])?;
                    match list(fields, "expressions") {
                        [k, v] => Ok((k, v)),
                        _ => Err(invalid()),
                    }
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(invalid()),
        }
    };
    if pairs.is_empty() {
        return Err(invalid());
    }
    let mut result: Vec<(String, String)> = Vec::new();
    for (key, value) in pairs {
        let k = literal(key)?;
        if result.iter().any(|(old, _)| old == k)
            || (value.get("column").is_none() && value.get("literal").is_none())
        {
            return Err(invalid());
        }
        let (v, ty) = expression(value, input, log)?;
        if ty != DuckdbType::INTEGER {
            return Err(invalid());
        }
        result.push((k.to_owned(), v));
    }
    Ok(result)
}

fn integer_key(node: &Value) -> Result<i32, Refusal> {
    let lit = &node["literal"];
    if !matches!(lit["literal_type"].as_str(), Some("number")) {
        return Err(invalid());
    }
    lit["value"]
        .as_str()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())
}

fn bin_count(
    base: &Value,
    key: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (op, [arg, rest @ ..]) = scalar(&base["function"])? else {
        return Err(invalid());
    };
    let n = integer_key(key)?;
    let (sql, ty) = expression(arg, input, log)?;
    if arg.get("column").is_none() {
        return Err(invalid());
    }
    match (op.as_str(), rest) {
        ("list_histogram", []) if ty == DuckdbType::list_of(DuckdbType::INTEGER) => Ok(format!(
            "NULLIF(CAST(ARRAY_SIZE(FILTER({sql}, v -> v = {n})) AS BIGINT), 0)"
        )),
        ("histogram", []) if ty == DuckdbType::INTEGER => {
            Ok(format!("NULLIF(COUNT_IF({sql} = {n}), 0)"))
        }
        ("histogram_exact", [bins]) if ty == DuckdbType::INTEGER && n != i32::MAX => {
            let keys = items(bins)?
                .iter()
                .map(integer_key)
                .collect::<Result<Vec<_>, _>>()?;
            if !keys.contains(&n) || !keys.windows(2).all(|p| p[0] < p[1]) {
                return Err(invalid());
            }
            Ok(format!("IF(COUNT({sql}) = 0, NULL, COUNT_IF({sql} = {n}))"))
        }
        _ => Err(invalid()),
    }
}

/// Only discard value expressions after proving they are total integer literals.
fn literal_contains(node: &Value, probe: &str) -> Result<String, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let pairs = &args[0]["array"]["expressions"][0]["function"]["args"][0];
    let failure = &args[1]["lambda"]["body"]["case"]["whens"][0][1]["cast"]["this"];
    let message = guard_failure(failure)?.ok_or_else(invalid)?;
    let guard = raised(literal(message)?);
    let mut keys: Vec<String> = Vec::new();
    let mut rows: Vec<String> = Vec::new();
    for pair in items(pairs)? {
        let fields = &pair["tuple"]["expressions"];
        let key = literal(&fields[0])?;
        let value = fields[1]["cast"]["this"]["cast"]["this"]["literal"]["value"]
            .as_str()
            .ok_or_else(invalid)?;
        let number = value.parse::<u32>().map_err(|_| invalid())?;
        let width = number.to_string().len();
        let source = key.replace('\'', "''");
        let target = string_literal(key);
        rows.push(format!(
            "('{source}', CAST(CAST({number} AS DECIMAL({width},0)) AS DECIMAL(38,0)))"
        ));
        keys.push(target);
    }
    let expected = format!(
        "list_transform([list_filter([{}], lambda pair: pair[1] IS NOT NULL)], lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) THEN CAST({guard} AS MAP(VARCHAR, DECIMAL(38,0))) ELSE map_from_entries(pairs) END)[1]",
        rows.join(", ")
    );
    if keys.is_empty() || !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    Ok(format!(
        "CASE WHEN SIZE(ARRAY_DISTINCT(ARRAY({0}))) < {1} THEN RAISE_ERROR({2}) ELSE ARRAY_CONTAINS(ARRAY({0}), {probe}) END",
        keys.join(", "),
        keys.len(),
        string_literal(literal(message)?)
    ))
}

pub(super) fn map_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if let Ok(sql) = map_cat(node, input, true) {
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((sql, DuckdbType::Boolean)));
    }
    if let Ok((op, [map, key])) = scalar(&node["function"])
        && matches!(op.as_str(), "map_contains")
        && map.get("subscript").is_some()
    {
        let _rule = log.rule(LIST_RULE);
        let (probe, DuckdbType::Varchar) = expression(key, input, log)? else {
            return Err(invalid());
        };
        return Ok(Some((literal_contains(map, &probe)?, DuckdbType::Boolean)));
    }
    let sub = &node["dot"]["this"]["subscript"];
    let call = &sub["this"]["function"];
    if call["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("map_entries"))
    {
        let _rule = log.rule(LIST_RULE);
        understood(&node["dot"], "dot", &["this", "field"])?;
        understood(sub, "subscript", &["this", "index"])?;
        let (_, [map]) = scalar(call)? else {
            return Err(invalid());
        };
        let index = usize::try_from(integer_key(&sub["index"])?)
            .map_err(|_| invalid())?
            .checked_sub(1)
            .ok_or_else(invalid)?;
        let pairs = entries(map, input, log)?;
        let (key, value) = pairs.get(index).ok_or_else(invalid)?;
        return Ok(Some(match node["dot"]["field"]["name"].as_str() {
            Some("key") => (string_literal(key), DuckdbType::Varchar),
            Some("value") => (value.clone(), DuckdbType::INTEGER),
            _ => return Err(invalid()),
        }));
    }
    if node["function"]["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("switch"))
    {
        let _rule = log.rule(LIST_RULE);
        let (_, [arg, map, fallback]) = scalar(&node["function"])? else {
            return Err(invalid());
        };
        let (sql, ty) = expression(arg, input, log)?;
        let fields = understood(&map["map"], "map", &["keys", "values"])?;
        let keys = list(fields, "keys");
        let values = list(fields, "values");
        if ty != DuckdbType::INTEGER || keys.is_empty() || keys.len() != values.len() {
            return Err(invalid());
        }
        let mut seen = std::collections::BTreeSet::<i32>::new();
        let mut result = format!("CASE {sql}");
        for (k, v) in keys.iter().zip(values) {
            let key = integer_key(k)?;
            if !seen.insert(key) {
                return Err(invalid());
            }
            result.push_str(&format!(" WHEN {key} THEN {}", integer_key(v)?));
        }
        return Ok(Some((
            format!("{result} ELSE {} END", integer_key(fallback)?),
            ty,
        )));
    }
    ordered_projection(node, input, log)
}

fn ordered_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let (name, base, args) = if let Some(sub) = node.get("subscript") {
        let base = sub["this"]
            .get("paren")
            .map_or(&sub["this"], |p| &p["this"]);
        if base.get("map").is_none() {
            return Ok(None);
        }
        understood(sub, "subscript", &["this", "index"])?;
        (
            "map_extract_value".to_owned(),
            base,
            std::slice::from_ref(&sub["index"]),
        )
    } else if let Some(call) = node.get("function")
        && call["name"].as_str().is_some_and(|s| {
            s.to_ascii_lowercase().starts_with("map_")
                || s.eq_ignore_ascii_case("cardinality")
                || s.eq_ignore_ascii_case("element_at")
        })
    {
        let (name, [base, args @ ..]) = scalar(call)? else {
            return Ok(None);
        };
        (name, base, args)
    } else {
        return Ok(None);
    };
    let base = if matches!(base["cast"]["to"]["data_type"].as_str(), Some("map")) {
        let cast = &base["cast"];
        understood(cast, "cast", &["this", "to"])?;
        if !matches!(
            cast["to"]["key_type"]["data_type"].as_str(),
            Some("var_char")
        ) || !matches!(cast["to"]["value_type"]["data_type"].as_str(), Some("int"))
        {
            return Err(invalid());
        }
        &cast["this"]
    } else {
        base
    };
    let op = base["function"]["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(
        op.as_str(),
        "histogram" | "histogram_exact" | "list_histogram"
    ) && let ("map_extract_value", [key]) = (name.as_str(), args)
    {
        let _rule = log.rule(LIST_RULE);
        return Ok(Some((
            bin_count(base, key, input, log)?,
            DuckdbType::Unsigned { bits: 64 },
        )));
    }
    if base.get("map").is_none()
        && !matches!(op.as_str(), "map" | "map_concat" | "map_from_entries")
    {
        return Ok(None);
    }
    let _rule = log.rule(LIST_RULE);
    let pairs = if matches!(op.as_str(), "map_concat") {
        let (_, [left, right]) = scalar(&base["function"])? else {
            return Err(invalid());
        };
        let mut result = entries(left, input, log)?;
        for (k, v) in entries(right, input, log)? {
            if let Some((_, old)) = result.iter_mut().find(|(key, _)| *key == k) {
                *old = v;
            } else {
                result.push((k, v));
            }
        }
        result
    } else {
        entries(base, input, log)?
    };
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let vals = || {
        pairs
            .iter()
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let int = DuckdbType::INTEGER;
    let boolean = DuckdbType::Boolean;
    let result = match (name.as_str(), args) {
        ("map_extract_value", [key]) => (
            lookup(literal(key)?)
                .unwrap_or("CAST(NULL AS INT)")
                .to_owned(),
            int,
        ),
        ("map_extract" | "element_at", [key]) => (
            lookup(literal(key)?).map_or_else(
                || "CAST(ARRAY() AS ARRAY<INT>)".to_owned(),
                |v| format!("ARRAY({v})"),
            ),
            DuckdbType::list_of(int),
        ),
        ("map_contains", [key]) => (lookup(literal(key)?).is_some().to_string(), boolean),
        ("map_contains_entry", [key, needle]) => {
            let (n, ty) = expression(needle, input, log)?;
            if ty != int || needle.get("literal").is_none() {
                return Err(invalid());
            }
            (
                lookup(literal(key)?)
                    .map_or_else(|| "FALSE".to_owned(), |v| format!("({v} <=> {n})")),
                boolean,
            )
        }
        ("map_contains_value", [needle]) => {
            let (n, ty) = expression(needle, input, log)?;
            if ty != int || needle.get("literal").is_none() {
                return Err(invalid());
            }
            (
                format!("COALESCE(ARRAY_CONTAINS(ARRAY({}), {n}), FALSE)", vals()),
                boolean,
            )
        }
        ("map_keys", []) => (
            format!(
                "ARRAY({})",
                pairs
                    .iter()
                    .map(|(k, _)| string_literal(k))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            DuckdbType::list_of(DuckdbType::Varchar),
        ),
        ("map_entries", []) => {
            let rows = pairs
                .iter()
                .map(|(key, value)| {
                    format!(
                        "NAMED_STRUCT('key', {}, 'value', {value})",
                        string_literal(key)
                    )
                })
                .collect::<Vec<_>>();
            (
                format!("ARRAY({})", rows.join(", ")),
                DuckdbType::Pairs(
                    Element::of(DuckdbType::Varchar).ok_or_else(invalid)?,
                    Element::of(int).ok_or_else(invalid)?,
                ),
            )
        }
        ("map_values", []) => (format!("ARRAY({})", vals()), DuckdbType::list_of(int)),
        ("cardinality", []) => (
            format!("CAST({} AS BIGINT)", pairs.len()),
            DuckdbType::Unsigned { bits: 64 },
        ),
        _ => return Ok(None),
    };
    Ok(Some(result))
}
