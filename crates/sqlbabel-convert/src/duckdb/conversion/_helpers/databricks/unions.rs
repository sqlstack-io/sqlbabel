//! A constructed UNION keeps its active tag even when the member is NULL.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{column, name, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside, understood};
use crate::duckdb::conversion::constants::STRUCT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn union_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let invalid = || {
        outside(
            "union_value",
            "expected a known integer member of the same name and type".to_owned(),
        )
    };
    let text = matches!(node["cast"]["to"]["data_type"].as_str(), Some("var_char"));
    let value = if text { &node["cast"]["this"] } else { node };
    let (base, key) = if let Some(dot) = node.get("dot") {
        let base = dot["this"]
            .get("paren")
            .map_or(&dot["this"], |p| &p["this"]);
        if !matches!(base["cast"]["to"]["data_type"].as_str(), Some("union"))
            && !matches!(base["function"]["name"].as_str(), Some(n) if n.eq_ignore_ascii_case("union_value"))
        {
            return Ok(None);
        }
        understood(dot, "dot", &["this", "field"])?;
        (base, Some(name(&dot["field"])?))
    } else if value["function"]["name"]
        .as_str()
        .is_some_and(|s| s.to_ascii_lowercase().starts_with("union_"))
    {
        match scalar(&value["function"])? {
            (op, [base, key]) if matches!(op.as_str(), "union_extract") && !text => {
                (base, Some(literal(key)?.to_owned()))
            }
            (op, [base]) if matches!(op.as_str(), "union_tag") && text => (base, None),
            (op, [_]) if matches!(op.as_str(), "union_value") && text => (value, None),
            _ => return Ok(None),
        }
    } else {
        return Ok(None);
    };
    let _rule = log.rule(STRUCT_RULE);
    if text {
        understood(&node["cast"], "cast", &["this", "to"])?;
    }
    let source = if matches!(base["cast"]["to"]["data_type"].as_str(), Some("union")) {
        understood(&base["cast"], "cast", &["this", "to"])?;
        &base["cast"]["this"]
    } else {
        base
    };
    let (op, [arg]) = scalar(&source["function"])? else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "union_value") {
        return Err(invalid());
    }
    let named = &arg["named_argument"];
    understood(named, "named_argument", &["name", "value", "separator"])?;
    let tag = name(&named["name"])?;
    let (col, ty) = column(&named["value"]["column"], &input.columns)?;
    if ty != DuckdbType::INTEGER || key.as_ref().is_some_and(|s| *s != tag) {
        return Err(invalid());
    }
    if let Some(cast) = base.get("cast") {
        let fields = cast["to"]["fields"].as_array().ok_or_else(invalid)?;
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for field in fields {
            let k = field[0].as_str().ok_or_else(invalid)?;
            if !seen.insert(k.to_ascii_lowercase())
                || !matches!(field[1]["data_type"].as_str(), Some("int" | "var_char"))
            {
                return Err(invalid());
            }
        }
        if !fields
            .iter()
            .any(|f| f[0] == tag && matches!(f[1]["data_type"].as_str(), Some("int")))
        {
            return Err(invalid());
        }
    }
    Ok(Some(if key.is_some() {
        (format!("`{col}`"), ty)
    } else if std::ptr::eq(value, base) {
        (
            format!("COALESCE(CAST(`{col}` AS STRING), 'NULL')"),
            DuckdbType::Varchar,
        )
    } else {
        (string_literal(&tag), DuckdbType::Varchar)
    }))
}
