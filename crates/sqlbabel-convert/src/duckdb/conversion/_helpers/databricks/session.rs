//! Session commands must never be accepted as a query inside another statement.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::buckets::canonical;
use crate::duckdb::conversion::_helpers::databricks::effects::unsupported;
use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};

fn zone(value: &Value) -> Result<String, Refusal> {
    let key = literal(value)?;
    let Some(zone) = canonical(key).filter(|zone| key.eq_ignore_ascii_case(zone)) else {
        return Err(unsupported("expected a supported canonical time zone"));
    };
    Ok(format!("SET TIME ZONE '{zone}'"))
}

fn timezone(key: &Value) -> bool {
    key["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("timezone") || s.eq_ignore_ascii_case("time zone"))
        && key["quoted"] != true
}

/// A bare USE may name a database or a schema in DuckDB. Only a qualified name resolves both.
pub(crate) fn session(node: &Value) -> Result<Option<String>, Refusal> {
    if let Some(command) = node.get("use")
        && let Some(parts) = command["parts"].as_array()
        && let [catalog, schema] = parts.as_slice()
    {
        understood(command, "use", &["this", "parts"])?;
        return Ok(Some(format!(
            "USE SCHEMA `{}`.`{}`",
            name(catalog)?,
            name(schema)?
        )));
    }
    if let Some(set) = node.get("set_statement")
        && let [item] = list(understood(set, "set_statement", &["items"])?, "items")
        && timezone(&item["name"]["identifier"])
        && (item["kind"].is_null() || matches!(item["kind"].as_str(), Some("SESSION")))
    {
        understood(item, "assignment", &["name", "kind", "value"])?;
        return zone(&item["value"]).map(Some);
    }
    if let Some(reset) = node.get("reset_statement")
        && timezone(&reset["name"]["identifier"])
    {
        understood(reset, "reset_statement", &["name"])?;
        return Ok(Some("RESET TIMEZONE".to_owned()));
    }
    if let Some(pragma) = node.get("pragma")
        && timezone(&pragma["name"])
        && pragma["use_assignment_syntax"] == true
    {
        understood(
            pragma,
            "pragma",
            &["name", "value", "use_assignment_syntax"],
        )?;
        return zone(&pragma["value"]).map(Some);
    }
    Ok(None)
}
