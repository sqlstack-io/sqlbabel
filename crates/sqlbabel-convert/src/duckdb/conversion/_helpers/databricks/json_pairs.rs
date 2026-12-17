//! Resolve pairs of known JSON documents without changing member order or SQL NULLs.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, string_literal};
use crate::duckdb::conversion::_helpers::expressions::json_literals::{
    Node, document, quoted, written,
};
use crate::duckdb::conversion::constants::JSON_NULL;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// Bound the number of branches generated for two independent input columns.
const MAX_PAIRS: usize = 256;

pub(super) fn pair(
    name: &str,
    (left, texts): (&str, &[String]),
    arg: &Value,
    input: &DatabricksInput,
) -> Option<(String, DuckdbType)> {
    let Ok((right, DuckdbType::Json)) = column(&arg["column"], &input.columns) else {
        return None;
    };
    let (_, patches) = input.text_values.iter().find(|(key, _)| *key == right)?;
    let contains = matches!(name, "json_contains");
    let (null, ty) = if contains {
        ("CAST(NULL AS BOOLEAN)", DuckdbType::Boolean)
    } else {
        ("CAST(NULL AS STRING)", DuckdbType::Json)
    };
    if patches.is_empty() || texts.is_empty() && contains {
        return Some((null.to_owned(), ty));
    }
    if texts.len().checked_mul(patches.len())? > MAX_PAIRS {
        return None;
    }
    let mut sql = format!("CASE `{right}`");
    for patch in patches {
        let rhs = document(patch)?;
        let default = if contains {
            null.to_owned()
        } else {
            string_literal(&written(&rhs)?)
        };
        sql.push_str(&format!(" WHEN {} THEN ", string_literal(patch)));
        if texts.is_empty() {
            sql.push_str(&default);
            continue;
        }
        sql.push_str(&format!("CASE `{left}`"));
        for text in texts {
            let lhs = document(text)?;
            let result = if contains {
                let Node::Scalar(needle) = &rhs else {
                    return None;
                };
                includes(&lhs, needle)?.to_string()
            } else {
                string_literal(&merge(name, &lhs, &rhs)?)
            };
            sql.push_str(&format!(" WHEN {} THEN {result}", string_literal(text)));
        }
        sql.push_str(&format!(" ELSE {default} END"));
    }
    Some((format!("{sql} ELSE {null} END"), ty))
}

fn includes(value: &Node, needle: &str) -> Option<bool> {
    match value {
        Node::Scalar(s) => {
            for token in [s.as_str(), needle] {
                if !token.starts_with('"') && !matches!(token, "null" | "false" | "true") {
                    let Ok(_) = token.parse::<i64>() else {
                        return None;
                    };
                }
            }
            return Some(s == needle || matches!((s.as_str(), needle), ("0", "-0") | ("-0", "0")));
        }
        Node::Array(items) => {
            for item in items {
                if includes(item, needle)? {
                    return Some(true);
                }
            }
        }
        Node::Object(fields) => {
            for (_, item) in fields {
                if includes(item, needle)? {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

fn flat(fields: &[(String, Node)]) -> bool {
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    fields.iter().all(|(key, value)| {
        keys.insert(key) && !key.contains('\\') && !matches!(value, Node::Object(_))
    })
}

fn merge(name: &str, left: &Node, right: &Node) -> Option<String> {
    if matches!(name, "json_deep_merge") && matches!(right, Node::Scalar(s) if s == JSON_NULL) {
        return written(left);
    }
    let (Node::Object(old), Node::Object(new)) = (left, right) else {
        return written(right);
    };
    if !flat(old) || !flat(new) {
        return None;
    }
    let diff = matches!(name, "json_merge_patch_diff");
    let deep = matches!(name, "json_deep_merge");
    let mut parts: Vec<String> = Vec::new();
    for (key, value) in old {
        let change = new.iter().find(|(k, _)| k == key);
        if change.is_none()
            || deep && matches!(change, Some((_, Node::Scalar(s))) if s == JSON_NULL)
        {
            let item = if diff {
                JSON_NULL.to_owned()
            } else {
                written(value)?
            };
            parts.push(format!("{}:{item}", quoted(key)));
        }
    }
    for (key, value) in new {
        let item = written(value)?;
        if diff {
            if let Some((_, prior)) = old.iter().find(|(k, _)| k == key)
                && written(prior)? == item
            {
                continue;
            }
        } else if item == JSON_NULL {
            continue;
        }
        parts.push(format!("{}:{item}", quoted(key)));
    }
    Some(format!("{{{}}}", parts.join(",")))
}
