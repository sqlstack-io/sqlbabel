//! Materialized views an effect case creates, schedules and refreshes: each a DuckDB table of the rows its query returned when created or last refreshed, which Databricks keeps until a refresh.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, relation_sql, unqualified,
};
use crate::databricks::conversion::_helpers::effects::maintenance::valued;
use crate::databricks::conversion::_helpers::effects::objects::view_query;
use crate::databricks::conversion::_helpers::support::tree::{node_kind, refused, refused_syntax};
use crate::databricks::conversion::constants::{
    DDL_RULE, INERT_STATEMENT, MATERIALIZED_STATEMENTS, MATERIALIZED_VIEW_KEY,
    MATERIALIZED_VIEW_UTILITIES, REFRESH_POLICIES, SCHEDULE_UNITS,
};

/// `CREATE [OR REPLACE] MATERIALIZED VIEW`, `ALTER MATERIALIZED VIEW` or `REFRESH MATERIALIZED VIEW`, written as the utility statement `kind`.
pub(crate) fn materialized_view(
    kind: &str,
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("utility_statement")?;
    match kind {
        "ALTER MATERIALIZED VIEW" => schedule(operands, catalog),
        "REFRESH MATERIALIZED VIEW" => refresh(operands, catalog),
        _ => create(
            kind == "CREATE OR REPLACE MATERIALIZED VIEW",
            operands,
            (catalog, log),
        ),
    }
}

/// The words a utility operand written as a property starts with.
fn words(operand: &Value) -> Option<&str> {
    operand
        .pointer("/property/this/var/this")
        .and_then(Value::as_str)
}

/// A refusal of a materialized-view statement no rule reads.
fn unread(statement: &str) -> Refusal {
    refused(
        "utility_statement",
        format!("no rule reads this {statement}"),
    )
}

/// `CREATE [OR REPLACE] MATERIALIZED VIEW [IF NOT EXISTS] name [REFRESH POLICY policy] AS query`: a DuckDB table of the query's rows, as Databricks computes them when it creates the view; the policy decides only how a later refresh runs.
fn create(
    replace: bool,
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let statement = "CREATE MATERIALIZED VIEW";
    let mut name: Option<String> = None;
    let mut if_not_exists = false;
    let mut query: Option<&Value> = None;
    for operand in operands {
        match (node_kind(operand), words(operand)) {
            (Some(("table", _)), _) if name.is_none() => name = Some(object_name(operand)?),
            (_, Some("IF NOT EXISTS"))
                if name.is_none() && !replace && valued(operand).is_none() =>
            {
                if_not_exists = true;
            }
            (_, Some(policy))
                if REFRESH_POLICIES.contains(&policy)
                    && name.is_some()
                    && query.is_none()
                    && valued(operand).is_none() => {}
            (_, Some("AS")) if name.is_some() && query.is_none() => query = valued(operand),
            _ => return Err(unread(statement)),
        }
    }
    let (Some(name), Some(query)) = (name, query) else {
        return Err(unread(statement));
    };
    unqualified(&name, "utility_statement")?;
    match catalog.relation(&name) {
        Ok(existing) if existing.materialized && replace => {}
        Ok(existing) if existing.materialized && if_not_exists => {
            return Ok(INERT_STATEMENT.to_owned());
        }
        Ok(_) => {
            return Err(refused(
                "utility_statement",
                format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
            ));
        }
        Err(_) => {}
    }
    let (sql, columns) = view_query(query, (&name, "utility_statement"), (catalog, log))?;
    let mut sources: Vec<String> = Vec::new();
    read_relations(query, &mut sources);
    catalog
        .relations
        .retain(|relation| !relation.name.eq_ignore_ascii_case(&name));
    catalog.relations.push(Relation {
        name: name.clone(),
        columns,
        materialized: true,
        materialized_query: sql.clone(),
        ..Relation::default()
    });
    catalog
        .materialized_sources
        .retain(|(view, _)| !view.eq_ignore_ascii_case(&name));
    catalog
        .stale_views
        .retain(|view| !view.eq_ignore_ascii_case(&name));
    catalog
        .materialized_sources
        .extend(sources.into_iter().map(|source| (name.clone(), source)));
    Ok(format!(
        "CREATE {}TABLE {} AS {sql}",
        if replace { "OR REPLACE " } else { "" },
        relation_sql(&name)
    ))
}

/// `REFRESH MATERIALIZED VIEW name [FULL]`: the view's query run again, replacing the rows it holds, as Databricks refreshes it before returning; `ASYNC`, which returns first, is refused.
fn refresh(operands: &[Value], catalog: &mut Catalog) -> Result<String, Refusal> {
    let statement = "REFRESH MATERIALIZED VIEW";
    let table = match operands {
        [table] => table,
        [table, full] if words(full) == Some("FULL") && valued(full).is_none() => table,
        _ => return Err(unread(statement)),
    };
    let Some(("table", _)) = node_kind(table) else {
        return Err(unread(statement));
    };
    let name = object_name(table)?;
    let relation = catalog.relation(&name)?;
    if !relation.materialized {
        return Err(refused(
            "utility_statement",
            format!("`{name}` is no materialized view, which Databricks rejects otherwise"),
        ));
    }
    let sql = format!(
        "CREATE OR REPLACE TABLE {} AS {}",
        relation_sql(&relation.name),
        relation.materialized_query
    );
    catalog
        .stale_views
        .retain(|view| !view.eq_ignore_ascii_case(&name));
    Ok(sql)
}

/// Refuses the statement `payload` of kind `kind` after the case created a materialized view unless it leaves every view as created: a CREATE TABLE, an INSERT, UPDATE or DELETE, or a materialized-view statement, none replacing a table, and none reading a view a write left stale before a refresh. A write to a table a view read leaves that view stale.
pub(crate) fn after_materialized(
    kind: &str,
    payload: &Value,
    catalog: &mut Catalog,
) -> Result<(), Refusal> {
    let refuse = |reason: &str| refused_syntax(MATERIALIZED_VIEW_KEY, reason.to_owned());
    let utility = payload.get("kind").and_then(Value::as_str);
    let kept = MATERIALIZED_STATEMENTS.contains(&kind)
        && payload.get("or_replace") != Some(&Value::Bool(true))
        && (kind != "utility_statement"
            || utility.is_some_and(|utility| MATERIALIZED_VIEW_UTILITIES.contains(&utility)));
    if !kept {
        return Err(refuse(
            "no rule converts a statement after a materialized view that may drop, replace, describe or refresh it otherwise",
        ));
    }
    let written = match kind {
        "insert" | "update" | "delete" => payload
            .get("table")
            .and_then(|table| object_name(table).ok()),
        _ => None,
    };
    if utility != Some("REFRESH MATERIALIZED VIEW") {
        let mut read: Vec<String> = written.iter().cloned().collect();
        read_relations(payload, &mut read);
        if read.iter().any(|name| {
            catalog
                .stale_views
                .iter()
                .any(|view| view.eq_ignore_ascii_case(name))
        }) {
            return Err(refuse(
                "no rule converts a read of a materialized view after a write to a table it read, before a refresh",
            ));
        }
    }
    if let Some(written) = written {
        let stale: Vec<String> = catalog
            .materialized_sources
            .iter()
            .filter(|(_, source)| source.eq_ignore_ascii_case(&written))
            .map(|(view, _)| view.clone())
            .collect();
        for view in stale {
            if !catalog.stale_views.contains(&view) {
                catalog.stale_views.push(view);
            }
        }
    }
    Ok(())
}

/// The names of the tables and views `query` reads, added to `read`.
pub(crate) fn read_relations(query: &Value, read: &mut Vec<String>) {
    match query {
        Value::Object(fields) => {
            if let Some(("table", _)) = node_kind(query)
                && let Ok(name) = object_name(query)
            {
                read.push(name);
            }
            for value in fields.values() {
                read_relations(value, read);
            }
        }
        Value::Array(items) => {
            for item in items {
                read_relations(item, read);
            }
        }
        _ => {}
    }
}

/// `ALTER MATERIALIZED VIEW name {ADD | ALTER} SCHEDULE EVERY n unit` or `DROP SCHEDULE` of a materialized view the case created: a schedule refreshes the view only once its interval passes, which no case waits for, so nothing. ADD of a view with a schedule, ALTER or DROP of one without, and an interval Databricks rejects are refused.
fn schedule(operands: &[Value], catalog: &mut Catalog) -> Result<String, Refusal> {
    let statement = "ALTER MATERIALIZED VIEW";
    let Some((table, rest)) = operands.split_first() else {
        return Err(unread(statement));
    };
    let Some(("table", _)) = node_kind(table) else {
        return Err(unread(statement));
    };
    let name = object_name(table)?;
    let relation = catalog.relation_mut(&name)?;
    if !relation.materialized {
        return Err(refused(
            "utility_statement",
            format!("`{name}` is no materialized view, which Databricks rejects otherwise"),
        ));
    }
    let scheduled = match rest {
        [action] if words(action) == Some("DROP SCHEDULE") && valued(action).is_none() => {
            if !relation.scheduled {
                return Err(refused(
                    "utility_statement",
                    format!("`{name}` has no schedule to drop, which Databricks rejects otherwise"),
                ));
            }
            false
        }
        [every, unit]
            if matches!(
                words(every),
                Some("ADD SCHEDULE EVERY" | "ALTER SCHEDULE EVERY")
            ) && valued(unit).is_none() =>
        {
            let count = valued(every)
                .and_then(|value| value.pointer("/literal/value"))
                .and_then(Value::as_str)
                .and_then(|count| count.parse::<u64>().ok());
            let most = words(unit).and_then(|unit| {
                SCHEDULE_UNITS
                    .iter()
                    .find(|(known, _)| *known == unit)
                    .map(|(_, most)| *most)
            });
            match (count, most) {
                (Some(count), Some(most)) if (1..=most).contains(&count) => {}
                _ => {
                    return Err(refused(
                        "utility_statement",
                        "no rule converts a schedule interval Databricks may reject".to_owned(),
                    ));
                }
            }
            let adding = words(every) == Some("ADD SCHEDULE EVERY");
            if adding == relation.scheduled {
                return Err(refused(
                    "utility_statement",
                    format!(
                        "`{name}` {} a schedule, which Databricks rejects otherwise",
                        if adding { "has" } else { "has no" }
                    ),
                ));
            }
            true
        }
        _ => return Err(unread(statement)),
    };
    relation.scheduled = scheduled;
    Ok(INERT_STATEMENT.to_owned())
}
