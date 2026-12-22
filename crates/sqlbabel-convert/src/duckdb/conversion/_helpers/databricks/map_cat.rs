//! The VARIANT output wrapper sorts keys after resolving overlaps in favour of the right map.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::OBJECT_KEY_EXISTS;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variance::bounded_integer;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

fn value(node: &Value, input: &DatabricksInput) -> Result<(String, String), Refusal> {
    if let Some(col) = node.get("column") {
        let key = bounded_integer(col, input)?;
        return Ok((
            qualified(col)?,
            format!("COALESCE(CAST(`{key}` AS STRING), 'null')"),
        ));
    }
    let cast = &node["cast"];
    let n = integer(&cast["this"]).ok_or_else(invalid)?;
    let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target_type(&cast["to"])?
    else {
        return Err(invalid());
    };
    if n.unsigned_abs().to_string().len() > usize::from(precision) {
        return Err(invalid());
    }
    Ok((
        format!("CAST({n} AS DECIMAL({precision},0))"),
        format!("'{n}'"),
    ))
}

fn constructor(
    node: &Value,
    input: &DatabricksInput,
    mut fields: BTreeMap<String, String>,
) -> Result<(String, BTreeMap<String, String>), Refusal> {
    let items = node
        .pointer(
            "/subscript/this/function/args/0/array/expressions/0/function/args/0/array/expressions",
        )
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let mut pairs: Vec<String> = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    for item in items {
        let pair = &item["tuple"]["expressions"];
        let key = literal(&pair[0])?;
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) || keys.contains(&key)
        {
            return Err(invalid());
        }
        keys.push(key);
        let (sql, target) = value(&pair[1]["cast"]["this"], input)?;
        pairs.push(format!("('{key}', CAST({sql} AS DECIMAL(38,0)))"));
        fields.insert(key.to_owned(), target);
    }
    if pairs.is_empty() {
        return Err(invalid());
    }
    let entries = pairs.join(", ");
    let error = raised(&tagged_message(OBJECT_KEY_EXISTS, "Duplicate field key"));
    let map = format!(
        "list_transform([list_filter([{entries}], lambda pair: pair[1] IS NOT NULL)], lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) THEN CAST({error} AS MAP(VARCHAR, DECIMAL(38,0))) ELSE map_from_entries(pairs) END)[1]"
    );
    Ok((map, fields))
}

pub(super) fn map_cat(
    expr: &Value,
    input: &DatabricksInput,
    null_test: bool,
) -> Result<String, Refusal> {
    let node = if null_test {
        &expr["paren"]["this"]["is_null"]["this"]
    } else {
        expr
    };
    let pair = node
        .pointer(
            "/function/args/0/subscript/this/function/args/0/array/expressions/0/tuple/expressions",
        )
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut guards: Vec<String> = Vec::new();
    let mut maps: Vec<String> = Vec::new();
    for arg in pair {
        let case = arg.pointer("/paren/this/case");
        let (map, updated) = constructor(case.map_or(arg, |c| &c["else_"]), input, fields)?;
        fields = updated;
        if let Some(case) = case {
            let col = &case["whens"][0][0]["paren"]["this"]["is_null"]["this"]["column"];
            let key = bounded_integer(col, input)?;
            guards.push(format!("`{key}` IS NULL"));
            maps.push(format!(
                "(CASE WHEN ({} IS NULL) THEN NULL ELSE {map} END)",
                qualified(col)?
            ));
        } else {
            maps.push(map);
        }
    }
    let [a, b] = maps.as_slice() else {
        return Err(invalid());
    };
    let source = format!(
        "to_json(list_transform([({a}, {b})], lambda maps: CASE WHEN maps[1] IS NOT NULL AND maps[2] IS NOT NULL THEN map_concat(maps[1], maps[2]) END)[1])"
    );
    let expected = if null_test {
        format!("({source} IS NULL)")
    } else {
        source
    };
    if !matches_formula(expr, &identify_raises(&expected).0)? {
        return Err(invalid());
    }
    if null_test && !guards.is_empty() {
        return Ok(format!("({})", guards.join(" OR ")));
    }
    if null_test || !guards.is_empty() {
        return Err(invalid());
    }
    let entries = fields
        .into_iter()
        .map(|(k, v)| format!("{}, {v}", string_literal(&format!(r#""{k}":"#))))
        .collect::<Vec<_>>();
    Ok(format!("CONCAT('{{', {}, '}}')", entries.join(", ',', ")))
}
