//! Subqueries may read the same inline relation as the enclosing SELECT.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::projection;
use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::constants::QUERY_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// For ALL, an inline relation is nonempty and a false comparison wins over an unknown one.
pub(super) fn subquery(
    kind: &str,
    payload: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let invalid = || {
        outside(
            kind,
            "expected one projection over the same inline relation".to_owned(),
        )
    };
    let Some((cte, outer)) = &input.relation else {
        return Err(invalid());
    };
    if input.outer.is_some() || input.generated.is_some() || !input.records.is_empty() {
        return Err(invalid());
    }
    let body = if matches!(kind, "in") {
        field(
            understood(payload, kind, &["this", "query", "not"])?,
            "query",
        )
    } else {
        let query = match kind {
            "exists" => &field(understood(payload, kind, &["this"])?, "this")["subquery"],
            "subquery" => payload,
            _ => &field(
                understood(payload, kind, &["this", "subquery", "op"])?,
                "subquery",
            )["subquery"],
        };
        field(understood(query, "subquery", &["this"])?, "this")
    };
    let select = understood(
        &body["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let ([relation], [item]) = (list(from, "expressions"), list(select, "expressions")) else {
        return Err(invalid());
    };
    let table = understood(&relation["table"], "table", &["name", "alias"])?;
    if !name(field(table, "name"))?.eq_ignore_ascii_case(cte) {
        return Err(invalid());
    }
    let alias = if field(table, "alias").is_null() {
        cte.clone()
    } else {
        name(field(table, "alias"))?
    };
    let mut inner = input.clone();
    inner.window = None;
    inner.outer = Some(outer.clone());
    inner.relation = Some((cte.clone(), alias.clone()));
    let mut source = format!("FROM `{cte}` AS `{alias}`");
    if !field(select, "where_clause").is_null() {
        let clause = understood(field(select, "where_clause"), "where", &["this"])?;
        let (predicate, DuckdbType::Boolean) = expression(field(clause, "this"), &inner, log)?
        else {
            return Err(invalid());
        };
        source.push_str(&format!(" WHERE {predicate}"));
    }
    if matches!(kind, "exists") && item.get("literal").is_some() {
        expression(item, &inner, log)?;
        return Ok((format!("EXISTS (SELECT 1 {source})"), DuckdbType::Boolean));
    }
    if matches!(kind, "subquery") {
        let (op, args) = scalar(&item["function"])?;
        if !matches!(op.as_str(), "count" | "min" | "max")
            || !matches!(args, [arg] if arg.get("star").is_some() || arg["column"].is_object() && arg["column"]["table"].is_null())
        {
            return Err(invalid());
        }
        let (sql, ty) = projection(item, &inner, log)?;
        return Ok((format!("(SELECT {sql} {source})"), ty));
    }
    if item.get("column").is_none() || !field(select, "where_clause").is_null() {
        return Err(invalid());
    }
    let (left, ty) = expression(&payload["this"], input, log)?;
    let (right, other) = expression(item, &inner, log)?;
    if !ty.is_integer() || ty != other || !item["column"]["table"].is_null() {
        return Err(invalid());
    }
    let sql = match (kind, payload["op"].as_str()) {
        ("in", _) => {
            let not = if payload["not"] == true { "NOT " } else { "" };
            format!(
                "({not}CASE WHEN {left} IS NULL THEN NULL WHEN {left} IN (SELECT {right} {source}) THEN TRUE WHEN (SELECT COUNT(*) = COUNT({right}) {source}) THEN FALSE ELSE NULL END)"
            )
        }
        ("any", Some("Eq")) => format!("{left} IN (SELECT {right} {source})"),
        ("all", Some("Gt")) => format!(
            "({left} > (SELECT MAX({right}) {source}) AND (SELECT IF(COUNT(*) = COUNT({right}), TRUE, NULL) {source}))"
        ),
        _ => return Err(invalid()),
    };
    Ok((sql, DuckdbType::Boolean))
}
