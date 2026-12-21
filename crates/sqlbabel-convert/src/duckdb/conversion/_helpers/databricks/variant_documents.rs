//! Canonicalise closed JSON inputs before rendering VARIANT text and path reads.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{formula, matches_formula};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::json_literals::{Node, document, written};
use crate::duckdb::conversion::_helpers::support::tree::outside;

pub(super) fn invalid() -> Refusal {
    outside(
        "variant_json_text_v2",
        "expected a closed JSON column with byte-preserving projections".to_owned(),
    )
}

/// Keep arrays positional. Object keys sort by unescaped UTF-8 bytes, without case folding.
fn sort_keys(node: &mut Node) -> Option<()> {
    match node {
        Node::Array(items) => items.iter_mut().try_for_each(sort_keys)?,
        Node::Object(items) => {
            items.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            if items.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                return None;
            }
            for (key, value) in items {
                if key.contains('\\') {
                    return None;
                }
                sort_keys(value)?;
            }
        }
        Node::Scalar(token) => {
            if !token.starts_with(['"', 't', 'f', 'n'])
                && !token.parse::<i64>().is_ok_and(|n| n.to_string() == *token)
            {
                return None;
            }
        }
    }
    Some(())
}

fn canonical(text: &str) -> Option<String> {
    if text.contains(['\\', '\u{7f}', '\u{2028}', '\u{2029}', '\u{feff}'])
        || text.chars().any(|c| ('\u{80}'..='\u{9f}').contains(&c))
    {
        return None;
    }
    if serde_json::from_str::<Value>(text).is_err() {
        return None;
    }
    let mut root = document(text)?;
    sort_keys(&mut root)?;
    written(&root)
}

/// Only the document path consumes a column of literal JSON or typed JSON nulls.
pub(super) fn document_input(mut node: &Value) -> Result<bool, Refusal> {
    if let Some(subquery) = node.pointer("/select/from/expressions/0/subquery/this") {
        node = subquery;
    }
    while let Some(union) = node.get("union") {
        node = &union["left"];
    }
    let cell = &node["select"]["expressions"][1]["alias"]["this"];
    Ok(cell["function"]["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        || matches_formula(cell, "CAST(NULL AS JSON)")?)
}

/// Replace only the document slot, leaving every clause and ordinal for the normal binder.
pub(super) fn normalize(node: &mut Value) -> Result<(), Refusal> {
    let mut pending = vec![node];
    while let Some(row) = pending.pop() {
        if row.get("union").is_some() {
            for (key, part) in row["union"].as_object_mut().into_iter().flatten() {
                if matches!(key.as_str(), "left" | "right") {
                    pending.push(part);
                }
            }
            continue;
        }
        if row["select"]["expressions"][0]["star"]["replace"].is_array() {
            pending.push(
                row.pointer_mut("/select/from/expressions/0/subquery/this")
                    .ok_or_else(invalid)?,
            );
            continue;
        }
        let items = row
            .pointer_mut("/select/expressions")
            .ok_or_else(invalid)?
            .as_array_mut()
            .ok_or_else(invalid)?;
        let [_, value, ..] = items.as_mut_slice() else {
            return Err(invalid());
        };
        let value = if value.get("alias").is_some() {
            &mut value["alias"]["this"]
        } else {
            value
        };
        if matches_formula(value, "CAST(NULL AS JSON)")? {
            *value = formula("CAST(NULL AS VARCHAR)")?;
            continue;
        }
        let (op, [arg]) = scalar(&value["function"])? else {
            return Err(invalid());
        };
        if !matches!(op.as_str(), "json") {
            return Err(invalid());
        }
        let text = canonical(literal(arg)?).ok_or_else(invalid)?;
        *value = arg.clone();
        value["literal"]["value"] = Value::String(text);
    }
    Ok(())
}
