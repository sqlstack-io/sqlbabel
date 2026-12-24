//! Subqueries may read the same inline relation as the enclosing SELECT.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::projection;
use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::query::{
    order_and_limit, project, relation, set_key, set_operation,
};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::QUERY_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// A filtered set can be empty even when the inline relation has rows.
fn quantified(
    (kind, op): (&str, &str),
    left: &str,
    right: &str,
    source: &str,
) -> Result<String, Refusal> {
    let empty = format!("(SELECT COUNT(*) {source}) = 0");
    let complete = format!("(SELECT COUNT(*) = COUNT({right}) {source})");
    let (test, identity) = match (kind, op) {
        ("all", "Gte") => (format!("{left} >= (SELECT MAX({right}) {source})"), "TRUE"),
        ("any", "Lt") => (format!("{left} < (SELECT MAX({right}) {source})"), "FALSE"),
        ("any", "Gt") => (format!("{left} > (SELECT MIN({right}) {source})"), "FALSE"),
        ("any", "Eq") | ("all", "Neq") => {
            let not = if matches!(kind, "all") { "NOT " } else { "" };
            return Ok(format!(
                "({not}CASE WHEN {empty} THEN FALSE WHEN {left} IS NULL THEN NULL WHEN {left} IN (SELECT {right} {source}) THEN TRUE WHEN {complete} THEN FALSE ELSE NULL END)"
            ));
        }
        _ => {
            return Err(outside(
                kind,
                "unsupported quantified comparison".to_owned(),
            ));
        }
    };
    let combine = if matches!(kind, "all") { "AND" } else { "OR" };
    Ok(format!(
        "(CASE WHEN {empty} THEN {identity} ELSE {test} {combine} IF({complete}, {identity}, NULL) END)"
    ))
}

fn filtered_projection(
    node: &Value,
    cte: &str,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DatabricksInput), Refusal> {
    let invalid = || outside("subquery", "expected matching projected columns".to_owned());
    let sub = understood(node, "subquery", &["this", "alias", "column_aliases"])?;
    let alias = name(field(sub, "alias"))?;
    let select = understood(
        &node["this"]["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(invalid());
    };
    let table = understood(&table["table"], "table", &["name"])?;
    let items = list(select, "expressions");
    let star = matches!(items, [item] if item.get("star").is_some());
    if !name(field(table, "name"))?.eq_ignore_ascii_case(cte)
        || !input.infinite.is_empty()
        || !input.records.is_empty()
        || !star
            && items
                .iter()
                .any(|item| item["alias"]["this"].get("column").is_none())
    {
        return Err(invalid());
    }
    let base = DatabricksInput {
        columns: if input.base_columns.is_empty() {
            input.columns.clone()
        } else {
            input.base_columns.clone()
        },
        relation: Some((cte.to_owned(), cte.to_owned())),
        ..DatabricksInput::default()
    };
    let (fields, mut output) = project(items, Some(&base), log)?;
    let aliases = list(sub, "column_aliases");
    if !(star && aliases.is_empty()) && aliases.len() != output.columns.len() {
        return Err(invalid());
    }
    for (key, (column, _)) in aliases.iter().zip(&output.columns) {
        if !name(key)?.eq_ignore_ascii_case(column) {
            return Err(invalid());
        }
    }
    let clause = understood(field(select, "where_clause"), "where", &["this"])?;
    let (filter, DuckdbType::Boolean) = expression(field(clause, "this"), &base, log)? else {
        return Err(invalid());
    };
    output.base_columns = base.columns;
    output.relation = Some((cte.to_owned(), alias.clone()));
    Ok((
        format!("(SELECT {fields} FROM `{cte}` WHERE {filter}) AS `{alias}`"),
        output,
    ))
}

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
    let comparison = matches!(kind, "all" | "any");
    if (input.outer.is_some() && !comparison)
        || input.generated.is_some()
        || !input.records.is_empty()
    {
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
    let (mut source, mut inner) = if !input.base_columns.is_empty() {
        if !matches!(kind, "exists") {
            return Err(invalid());
        }
        let (sql, derived) = filtered_projection(&relation["subquery"], cte, input, log)?;
        if derived.columns != input.columns {
            return Err(invalid());
        }
        (format!("FROM {sql}"), derived)
    } else {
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
        inner.relation = Some((cte.clone(), alias.clone()));
        (format!("FROM `{cte}` AS `{alias}`"), inner)
    };
    inner.outer = (!comparison).then(|| outer.clone());
    if !field(select, "where_clause").is_null() {
        let clause = understood(field(select, "where_clause"), "where", &["this"])?;
        let filter = field(clause, "this");
        let term = filter.get("paren").map_or(filter, |p| &p["this"]);
        if comparison
            && (!term["eq"]["left"]["column"].is_object()
                || !term["eq"]["right"]["literal"].is_object())
        {
            return Err(invalid());
        }
        let (predicate, DuckdbType::Boolean) = expression(field(clause, "this"), &inner, log)?
        else {
            return Err(invalid());
        };
        source.push_str(&format!(" WHERE {predicate}"));
    }
    let item = if let Some(alias) = item.get("alias") {
        understood(alias, "alias", &["this", "alias"])?;
        name(&alias["alias"])?;
        &alias["this"]
    } else {
        item
    };
    if matches!(kind, "exists")
        && (item.get("literal").is_some()
            || item.get("column").is_some()
            || item["cast"]["this"].get("literal").is_some())
    {
        expression(item, &inner, log)?;
        return Ok((format!("EXISTS (SELECT 1 {source})"), DuckdbType::Boolean));
    }
    if matches!(kind, "subquery") {
        return scalar_query(item, &inner, &source, log);
    }
    if item.get("column").is_none() {
        return Err(invalid());
    }
    let (left, ty) = expression(&payload["this"], input, log)?;
    let (right, other) = expression(item, &inner, log)?;
    if comparison
        && ty == other
        && matches!(ty, DuckdbType::Decimal { .. })
        && payload["this"].get("column").is_some()
    {
        let sql = quantified(
            (kind, payload["op"].as_str().ok_or_else(invalid)?),
            &left,
            &right,
            &source,
        )?;
        return Ok((sql, DuckdbType::Boolean));
    }
    if !field(select, "where_clause").is_null() {
        return Err(invalid());
    }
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

fn scalar_query(
    item: &Value,
    inner: &DatabricksInput,
    source: &str,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let invalid = || outside("subquery", "expected a scalar aggregate".to_owned());
    if let Some(cast) = item.get("cast") {
        understood(cast, "cast", &["this", "to"])?;
        let ty = target_type(&cast["to"])?;
        if matches!(
            ty,
            DuckdbType::Decimal {
                precision: 18,
                scale: 0
            }
        ) && let (op, [arg]) = scalar(&cast["this"]["function"])?
            && matches!(op.as_str(), "count")
            && arg.get("star").is_some()
        {
            let (count, _) = projection(&cast["this"], inner, log)?;
            return Ok((
                format!("(SELECT CAST({count} AS DECIMAL(18,0)) {source})"),
                ty,
            ));
        }
        return Err(invalid());
    }
    let (op, args) = scalar(&item["function"])?;
    if !matches!(op.as_str(), "count" | "min" | "max")
        || !matches!(args, [arg] if arg.get("star").is_some() || arg["column"].is_object() && arg["column"]["table"].is_null())
    {
        return Err(invalid());
    }
    let (sql, ty) = projection(item, inner, log)?;
    Ok((format!("(SELECT {sql} {source})"), ty))
}

pub(super) fn derived_query(
    derived: &Value,
    fixture: Option<(String, DatabricksInput)>,
    log: &ProvenanceLog,
) -> Result<(String, DatabricksInput), Refusal> {
    if fixture.is_none()
        && let Some((kind @ ("except" | "intersect" | "union"), op)) =
            node_kind(&derived["subquery"]["this"])
    {
        let sub = understood(&derived["subquery"], "subquery", &["this", "alias"])?;
        let alias = name(field(sub, "alias"))?;
        let (sql, columns) = set_operation(kind, op, log)?;
        return Ok((
            format!(" FROM ({sql}) AS `{alias}`"),
            DatabricksInput {
                columns,
                relation: Some((alias.clone(), alias)),
                ..DatabricksInput::default()
            },
        ));
    }
    if derived["subquery"]["alias"].is_object()
        && derived["subquery"]["this"]["select"]["from"]["expressions"][0]["function"]["name"]
            .as_str()
            .is_some_and(|op| op.eq_ignore_ascii_case("range"))
    {
        let sub = understood(&derived["subquery"], "subquery", &["this", "alias"])?;
        let alias = name(field(sub, "alias"))?;
        let nested = understood(
            &field(sub, "this")["select"],
            "select",
            &["from", "expressions"],
        )?;
        let (from, source) = relation(nested, None, log)?;
        let (sql, output) = project(list(nested, "expressions"), Some(&source), log)?;
        if !output.columns.iter().all(|(_, ty)| set_key(*ty)) || log.divergence_mark() > 0 {
            return Err(outside(
                "subquery",
                "expected exact scalar projections".to_owned(),
            ));
        }
        return Ok((
            format!(" FROM (SELECT {sql}{from}) AS `{alias}`"),
            DatabricksInput {
                columns: output.columns,
                relation: Some((alias.clone(), alias)),
                integer_series: source.integer_series,
                ..DatabricksInput::default()
            },
        ));
    }
    if derived["subquery"]["this"]["select"]["where_clause"].is_object()
        && derived["subquery"]["alias"].is_object()
    {
        let (cte, input) =
            fixture.ok_or_else(|| outside("from", "expected an inline relation".to_owned()))?;
        let (sql, output) = filtered_projection(&derived["subquery"], &cte, &input, log)?;
        return Ok((format!(" FROM {sql}"), output));
    }
    let sub = understood(&derived["subquery"], "subquery", &["this"])?;
    let nested = understood(
        &field(sub, "this")["select"],
        "select",
        &["from", "expressions", "order_by", "limit"],
    )?;
    let tables = understood(field(nested, "from"), "from", &["expressions"])?;
    if !matches!(list(tables,"expressions"), [table] if table.get("table").is_some() || table["subquery"]["this"]["pivot"].is_object())
    {
        return Err(outside(
            "subquery",
            "expected an inline table projection".to_owned(),
        ));
    }
    let (from, source) = relation(nested, fixture, log)?;
    let (sql, output) = project(list(nested, "expressions"), Some(&source), log)?;
    if !output.columns.iter().all(|(_, ty)| set_key(*ty)) || log.divergence_mark() > 0 {
        return Err(outside(
            "subquery",
            "expected exact scalar projections".to_owned(),
        ));
    }
    let suffix = order_and_limit(nested, &source, &output.columns, log)?;
    Ok((
        format!(" FROM (SELECT {sql}{from}{suffix}) AS `v`"),
        DatabricksInput {
            columns: output.columns,
            ..DatabricksInput::default()
        },
    ))
}
