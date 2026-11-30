//! The rows an effect case inserts, updates, deletes and truncates, `SELECT INTO`, and prepared statements.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, assignable, object_name, relation_scope, row_site, stored_value,
    written_name,
};
use crate::postgres::conversion::_helpers::effects::objects::query;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::support::scope::{Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{DML_RULE, PREPARED_RULE};
use crate::postgres::conversion::models::PostgresType;

/// `INSERT INTO table [(columns)] VALUES ... | query`, each value stored as written.
pub(crate) fn insert(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let insert = understood(
        payload,
        "insert",
        &["table", "columns", "values", "query", "default_values"],
    )?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(insert, "table"))?;
    let relation: Relation = catalog.relation(&name)?.clone();
    if relation.view {
        return Err(refused(
            "insert",
            "no rule converts an INSERT into a view".to_owned(),
        ));
    }
    let named: Vec<String> = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let mut targets: Vec<(String, PostgresType)> = Vec::new();
    for column in &named {
        let found = relation
            .columns
            .iter()
            .find(|(existing, _)| existing == column);
        let Some(found) = found else {
            return Err(refused(
                "column",
                format!("`{column}` is no column of `{name}`"),
            ));
        };
        targets.push(found.clone());
    }
    if named.is_empty() {
        targets = relation.columns.clone();
    }
    let columns = match named.is_empty() {
        true => String::new(),
        false => format!(
            " ({})",
            named
                .iter()
                .map(|column| quoted(column))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    let head = format!("INSERT INTO {}{columns}", written_name(&name));
    if flag(insert, "default_values") {
        return Ok(format!("{head} DEFAULT VALUES"));
    }
    if !field(insert, "query").is_null() {
        let (sql, selected) = query(field(insert, "query"), (catalog, log))?;
        if selected.len() != targets.len() {
            return Err(refused(
                "insert",
                "the query selects another number of columns than the INSERT names".to_owned(),
            ));
        }
        for ((_, from), (_, to)) in selected.iter().zip(&targets) {
            assignable(&typed(*from), *to)?;
        }
        return Ok(format!("{head} {sql}"));
    }
    let empty = Scope::default();
    let mut rows: Vec<String> = Vec::new();
    for row in field(insert, "values")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let values = row.as_array().map(Vec::as_slice).unwrap_or_default();
        if values.len() != targets.len() {
            return Err(refused(
                "values",
                "a row of another number of values than the INSERT names".to_owned(),
            ));
        }
        let mut written: Vec<String> = Vec::new();
        for (value, (_, target)) in values.iter().zip(&targets) {
            written.push(stored_value(value, (*target, &empty), (catalog, log))?);
        }
        rows.push(format!("({})", written.join(", ")));
    }
    match rows.is_empty() {
        true => Err(refused("insert", "the INSERT has no rows".to_owned())),
        false => Ok(format!("{head} VALUES {}", rows.join(", "))),
    }
}

/// A value of `data_type` that is no literal.
fn typed(data_type: PostgresType) -> crate::postgres::conversion::models::Emitted {
    crate::postgres::conversion::models::Emitted {
        sql: String::new(),
        data_type,
        literal: None,
    }
}

/// `UPDATE table SET column = value, ... [WHERE condition]`, each value read from the row before the update.
pub(crate) fn update(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let update = understood(payload, "update", &["table", "set", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(update, "table"))?;
    let relation = catalog.relation(&name)?.clone();
    let scope = relation_scope(&relation);
    let mut assignments: Vec<String> = Vec::new();
    for pair in list(update, "set") {
        let [column, value] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("set", "no rule reads this assignment".to_owned()));
        };
        let column = identifier(column)?;
        let Some((_, target)) = scope.column(&column).cloned() else {
            return Err(refused(
                "column",
                format!("`{column}` is no column of `{name}`"),
            ));
        };
        let value = stored_value(value, (target, &scope), (catalog, log))?;
        assignments.push(format!("{} = {value}", quoted(&column)));
    }
    let filter = condition(field(update, "where_clause"), &scope, log)?;
    Ok(format!(
        "UPDATE {} SET {}{filter}",
        written_name(&name),
        assignments.join(", ")
    ))
}

/// `DELETE FROM table [WHERE condition]`.
pub(crate) fn delete(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let delete = understood(payload, "delete", &["table", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(delete, "table"))?;
    let scope = relation_scope(catalog.relation(&name)?);
    let filter = condition(field(delete, "where_clause"), &scope, log)?;
    Ok(format!("DELETE FROM {}{filter}", written_name(&name)))
}

/// ` WHERE condition` over the row, or nothing without one.
fn condition(node: &Value, scope: &Scope, log: &ProvenanceLog) -> Result<String, Refusal> {
    if node.is_null() {
        return Ok(String::new());
    }
    let clause = understood(node, "where", &["this"])?;
    let site = Site {
        filter: true,
        ..row_site(scope, log)
    };
    let condition = expression(field(clause, "this"), site)?;
    match condition.data_type {
        PostgresType::Boolean | PostgresType::Null => Ok(format!(" WHERE {}", condition.sql)),
        other => Err(refused(
            "where",
            format!("a {} condition, which PostgreSQL refuses", other.name()),
        )),
    }
}

/// `TRUNCATE table, ...`, one DuckDB `TRUNCATE` per table, each a table the case defined so none fails after another truncated; restarting identities is refused, as DuckDB has no identity columns.
pub(crate) fn truncate(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let truncate = understood(payload, "truncate", &["target", "table", "extra_tables"])?;
    let _rule = log.rule(DML_RULE);
    if field(truncate, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule converts this TRUNCATE".to_owned(),
        ));
    }
    let mut tables: Vec<&Value> = vec![field(truncate, "table")];
    for extra in list(truncate, "extra_tables") {
        tables.push(field(
            understood(extra, "truncate_table", &["table"])?,
            "table",
        ));
    }
    let mut written: Vec<String> = Vec::new();
    for table in tables {
        let name = object_name(table)?;
        let relation = catalog.relation(&name)?;
        if relation.view {
            return Err(refused(
                "truncate",
                "PostgreSQL truncates no view".to_owned(),
            ));
        }
        written.push(format!("TRUNCATE {}", written_name(&name)));
    }
    Ok(written.join("; "))
}

/// `SELECT ... INTO table`, which creates the table from the query: DuckDB's `CREATE TABLE ... AS`.
pub(crate) fn select_into(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some(select) = payload.as_object() else {
        return Err(refused("select", "the SELECT has no fields".to_owned()));
    };
    let into = understood(field(select, "into"), "into", &["this"])?;
    let Some(("table", target)) = node_kind(field(into, "this")) else {
        return Err(refused("into", "SELECT INTO names no table".to_owned()));
    };
    let name = object_name(target)?;
    let _rule = log.rule(DML_RULE);
    let mut query_payload = select.clone();
    query_payload.remove("into");
    let (sql, columns) = query(
        &serde_json::json!({ "select": Value::Object(query_payload) }),
        (catalog, log),
    )?;
    catalog.add(Relation {
        name: name.clone(),
        columns,
        view: false,
        serials: Vec::new(),
    });
    Ok(format!("CREATE TABLE {} AS {sql}", written_name(&name)))
}

/// `PREPARE name [(types)] AS statement`, its positional parameters typed by the columns they are stored in; DuckDB declares no parameter types, so declared ones go only when each is the type its column gives it.
pub(crate) fn prepare(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
    convert: impl Fn(&Value, (&mut Catalog, &ProvenanceLog)) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    let prepare = understood(
        payload,
        "prepare",
        &["name", "statement", "parameter_types"],
    )?;
    let _rule = log.rule(PREPARED_RULE);
    let name = identifier(field(prepare, "name"))?;
    let declared: Vec<CastTarget> = list(prepare, "parameter_types")
        .iter()
        .map(cast_target)
        .collect::<Result<_, _>>()?;
    catalog.parameters = Some(Vec::new());
    let converted = convert(field(prepare, "statement"), (catalog, log));
    let parameters = catalog.parameters.take().unwrap_or_default();
    let statement = converted?;
    let same = declared.len() == parameters.len()
        && declared
            .iter()
            .zip(&parameters)
            .all(|(declared, inferred)| *declared == CastTarget::Exact(*inferred));
    if !declared.is_empty() && !same {
        return Err(refused(
            "prepare",
            "a declared parameter type differs from the type its column gives it, which DuckDB cannot declare"
                .to_owned(),
        ));
    }
    catalog.prepared.retain(|(existing, _)| *existing != name);
    catalog.prepared.push((name.clone(), parameters));
    Ok(format!("PREPARE {} AS {statement}", quoted(&name)))
}

/// `EXECUTE name(arguments)`, each argument stored as written in its parameter's type.
pub(crate) fn execute(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let execute = understood(payload, "execute", &["this", "arguments", "prepared"])?;
    let _rule = log.rule(PREPARED_RULE);
    let statement = field(execute, "this");
    let name = identifier(node_kind(statement).map_or(statement, |(_, payload)| payload))?;
    let Some((_, parameters)) = catalog
        .prepared
        .iter()
        .find(|(existing, _)| *existing == name)
    else {
        return Err(refused(
            "execute",
            format!("this script doesn't prepare a statement named `{name}`"),
        ));
    };
    let arguments = list(execute, "arguments");
    if arguments.len() != parameters.len() {
        return Err(refused(
            "execute",
            "the EXECUTE passes another number of arguments than the statement takes".to_owned(),
        ));
    }
    let empty = Scope::default();
    let mut written: Vec<String> = Vec::new();
    for (argument, parameter) in arguments.iter().zip(parameters.clone()) {
        let value = expression(argument, row_site(&empty, log))?;
        assignable(&value, parameter)?;
        written.push(value.sql);
    }
    Ok(format!("EXECUTE {}({})", quoted(&name), written.join(", ")))
}
