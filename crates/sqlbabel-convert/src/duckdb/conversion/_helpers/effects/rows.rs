//! DML in an effect case: rows inserted, updated, deleted, truncated and merged in the tables the case made.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::effects::catalog::{
    Catalog, Parameter, Table, object_name, path, qualified, relation,
};
use crate::duckdb::conversion::_helpers::effects::prepared::bind;
use crate::duckdb::conversion::_helpers::effects::statements::{
    Context, condition, joined, named, read_relation, stored_value, value,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::queries::query::query;
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::UPDATE_MATCH_DIVERGENCE;
use crate::duckdb::conversion::models::{DuckdbType, Emitted};

/// `INSERT INTO t [(columns)] VALUES ...`, `... SELECT ...` or `INSERT INTO t BY NAME SELECT ...`, each value one the column holds as DuckDB does. `OR REPLACE`, `ON CONFLICT` and `RETURNING` refuse: the first two need a key BigQuery enforces, and BigQuery's DML returns no rows.
pub(crate) fn insert(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<String, Refusal> {
    inserted(payload, catalog, context, false).map(|(sql, _, _)| sql)
}

/// `insert` of the statement `PREPARE` holds, with each parameter that is a whole value of a VALUES row written as a BigQuery named parameter of the type of the column it fills, as DuckDB types it; those parameters in the order DuckDB numbers them, and the table it inserts into. A parameter anywhere else is refused.
pub(crate) fn prepared_insert<'a>(
    payload: &Value,
    catalog: &'a Catalog,
    context: Context<'_>,
) -> Result<(String, Vec<Parameter>, &'a Table), Refusal> {
    inserted(payload, catalog, context, true)
}

/// `insert`, and where `prepared`, with each parameter that is a whole value of a VALUES row bound: the SQL, those parameters and the table it inserts into.
fn inserted<'a>(
    payload: &Value,
    catalog: &'a Catalog,
    context: Context<'_>,
    prepared: bool,
) -> Result<(String, Vec<Parameter>, &'a Table), Refusal> {
    let node = understood(payload, "insert", &["table", "columns", "query", "by_name"])?;
    let name = qualified(field(node, "table"))?;
    let table = catalog.table((&name.0, &name.1))?;
    let listed = list(node, "columns")
        .iter()
        .map(object_name)
        .collect::<Result<Vec<String>, Refusal>>()?;
    let target = path((&name.0, &name.1));
    let source = field(node, "query");
    if let Some(("values", values)) = node_kind(source) {
        if flag(node, "by_name") {
            return Err(refused(
                "insert",
                "BY NAME reads names VALUES has none of".to_owned(),
            ));
        }
        let columns = targets(table, &listed)?;
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut rows: Vec<String> = Vec::new();
        for row in list(
            understood(values, "values", &["expressions"])?,
            "expressions",
        ) {
            let items = list(understood(row, "row", &["expressions"])?, "expressions");
            if items.len() != columns.len() {
                return Err(refused(
                    "insert",
                    format!(
                        "a row holds {} values for {} columns",
                        items.len(),
                        columns.len()
                    ),
                ));
            }
            let mut stored: Vec<String> = Vec::new();
            for (item, (column, data_type)) in items.iter().zip(&columns) {
                stored.push(match node_kind(item) {
                    Some(("parameter", parameter)) if prepared => {
                        let (sql, new) = bind(parameter, (column, *data_type), &parameters)?;
                        parameters.extend(new);
                        sql
                    }
                    _ => stored_value(
                        &value(item, &Scope::default(), context)?,
                        (column, *data_type),
                    )?,
                });
            }
            rows.push(format!("({})", stored.join(", ")));
        }
        return Ok((
            format!(
                "INSERT INTO {target}{} VALUES {}",
                column_list(&listed),
                rows.join(", ")
            ),
            parameters,
            table,
        ));
    }
    if prepared {
        return Err(refused(
            "prepare",
            "no rule converts PREPARE of an INSERT from a query, whose tables DuckDB binds again at EXECUTE"
                .to_owned(),
        ));
    }
    let by_name = flag(node, "by_name");
    let (sql, produced) = query(source, context.0, context.1, Some(&catalog.scope(!by_name)))?;
    let names = match by_name {
        true => produced.iter().map(|(column, _)| column.clone()).collect(),
        false => listed,
    };
    let columns = targets(table, &names)?;
    if produced.len() != columns.len() {
        return Err(refused(
            "insert",
            format!(
                "the query returns {} columns for {} columns",
                produced.len(),
                columns.len()
            ),
        ));
    }
    for ((_, data_type), (column, wanted)) in produced.iter().zip(&columns) {
        stored_value(
            &computed(String::new(), *data_type, true),
            (column, *wanted),
        )?;
    }
    Ok((
        format!("INSERT INTO {target}{} {sql}", column_list(&names)),
        Vec::new(),
        table,
    ))
}

/// `UPDATE t SET ... [FROM u] [WHERE ...]`, BigQuery's needing `WHERE TRUE` where DuckDB's has none. With `FROM`, a target row matching several source rows takes one of their values in DuckDB, where BigQuery raises, so the conversion relies on that loud divergence.
pub(crate) fn update(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<String, Refusal> {
    let node = understood(
        payload,
        "update",
        &["table", "set", "where_clause", "from_clause"],
    )?;
    let name = qualified(field(node, "table"))?;
    let table = catalog.table((&name.0, &name.1))?;
    let sources: &[Value] = match field(node, "from_clause") {
        Value::Null => &[],
        from => list(understood(from, "from", &["expressions"])?, "expressions"),
    };
    let (scope, head, from) = match sources {
        [] => (relation(table), path((&name.0, &name.1)), String::new()),
        [source] => {
            let other = distinct_source(table, read_relation(source, catalog)?)?;
            let (scope, items) = joined(&[table, other])?;
            context.0.divergence(UPDATE_MATCH_DIVERGENCE, "update");
            (scope, items[0].clone(), format!(" FROM {}", items[1]))
        }
        _ => {
            return Err(refused(
                "update",
                "no rule converts an UPDATE reading several relations besides its target"
                    .to_owned(),
            ));
        }
    };
    let sets = assignments(list(node, "set"), table, &scope, context)?;
    let test = condition(field(node, "where_clause"), &scope, context)?;
    Ok(format!("UPDATE {head} SET {sets}{from} WHERE {test}"))
}

/// `DELETE FROM t [USING u] [WHERE ...]`: BigQuery's needs a `WHERE`, `TRUE` where DuckDB's has none, and has no `USING`, so a row is deleted where `EXISTS` finds a source row the condition holds for, as DuckDB deletes it.
pub(crate) fn delete(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<String, Refusal> {
    let node = understood(payload, "delete", &["table", "where_clause", "using"])?;
    let name = qualified(field(node, "table"))?;
    let table = catalog.table((&name.0, &name.1))?;
    match list(node, "using") {
        [] => {
            let test = condition(field(node, "where_clause"), &relation(table), context)?;
            Ok(format!(
                "DELETE FROM {} WHERE {test}",
                path((&name.0, &name.1))
            ))
        }
        [source] => {
            let other = distinct_source(table, named(source, catalog)?)?;
            let (scope, items) = joined(&[table, other])?;
            let test = condition(field(node, "where_clause"), &scope, context)?;
            Ok(format!(
                "DELETE FROM {} WHERE EXISTS (SELECT 1 FROM {} WHERE {test})",
                items[0], items[1]
            ))
        }
        _ => Err(refused(
            "delete",
            "no rule converts a DELETE reading several relations besides its target".to_owned(),
        )),
    }
}

/// `TRUNCATE [TABLE] t`.
pub(crate) fn truncate(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let node = understood(payload, "truncate", &["table", "target"])?;
    if field(node, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule truncates anything but a table".to_owned(),
        ));
    }
    let name = qualified(field(node, "table"))?;
    catalog.table((&name.0, &name.1))?;
    Ok(format!("TRUNCATE TABLE {}", path((&name.0, &name.1))))
}

/// `MERGE INTO t USING u ON ... | USING (columns)` with `WHEN [NOT] MATCHED` clauses that update, delete or insert. `USING (columns)` is equality of the columns both relations name. Both engines raise where a target row matches several source rows.
pub(crate) fn merge(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<String, Refusal> {
    let node = understood(
        payload,
        "merge",
        &["this", "using", "on", "using_cond", "whens"],
    )?;
    let target = read_relation(field(node, "this"), catalog)?;
    let target = catalog.table((&target.dataset, &target.name))?;
    let source = distinct_source(target, read_relation(field(node, "using"), catalog)?)?;
    let (scope, items) = joined(&[target, source])?;
    let (inserted, _) = joined(&[source])?;
    let on = match (field(node, "on"), field(node, "using_cond")) {
        (on, Value::Null) if !on.is_null() => test_of(on, &scope, context)?,
        (Value::Null, using) if !using.is_null() => {
            test_of(&shared_columns(using, (target, source))?, &scope, context)?
        }
        _ => {
            return Err(refused(
                "merge",
                "the MERGE names no match condition".to_owned(),
            ));
        }
    };
    let whens = match node_kind(field(node, "whens")) {
        Some(("whens", whens)) => {
            list(understood(whens, "whens", &["expressions"])?, "expressions")
        }
        _ => &[],
    };
    if whens.is_empty() {
        return Err(refused("merge", "the MERGE has no WHEN clause".to_owned()));
    }
    let clauses = whens
        .iter()
        .map(|when| when_clause(when, target, (&scope, &inserted), context))
        .collect::<Result<Vec<String>, Refusal>>()?;
    Ok(format!(
        "MERGE {} USING {} ON {on} {}",
        items[0],
        items[1],
        clauses.join(" ")
    ))
}

/// One `WHEN [NOT] MATCHED THEN ...` clause as BigQuery's: conditions and updates read `scope`, the target and source joined; a NOT MATCHED INSERT's values read `inserted`, the source alone, as there is no target row.
fn when_clause(
    when: &Value,
    target: &Table,
    (scope, inserted): (&Scope, &Scope),
    context: Context<'_>,
) -> Result<String, Refusal> {
    let Some(("when", when)) = node_kind(when) else {
        return Err(refused(
            "merge",
            "the WHEN clause is no single node".to_owned(),
        ));
    };
    let when = understood(when, "when", &["matched", "then"])?;
    let matched = match node_kind(field(when, "matched")) {
        Some(("boolean", boolean)) => flag(understood(boolean, "boolean", &["value"])?, "value"),
        _ => {
            return Err(refused(
                "merge",
                "the WHEN clause names no match".to_owned(),
            ));
        }
    };
    let Some(("merge_action", action)) = node_kind(field(when, "then")) else {
        return Err(refused(
            "merge",
            "the WHEN clause takes no action".to_owned(),
        ));
    };
    let action = understood(
        action,
        "merge_action",
        &["kind", "set", "values", "columns"],
    )?;
    let then = match (field(action, "kind").as_str(), matched) {
        (Some("UPDATE"), true) => {
            format!(
                "UPDATE SET {}",
                assignments(list(action, "set"), target, scope, context)?
            )
        }
        (Some("DELETE"), true) => "DELETE".to_owned(),
        (Some("INSERT"), false) => {
            let listed = list(action, "columns")
                .iter()
                .map(object_name)
                .collect::<Result<Vec<String>, Refusal>>()?;
            let columns = targets(target, &listed)?;
            let items = list(action, "values");
            if items.len() != columns.len() {
                return Err(refused(
                    "merge",
                    format!(
                        "the INSERT holds {} values for {} columns",
                        items.len(),
                        columns.len()
                    ),
                ));
            }
            let stored = items
                .iter()
                .zip(&columns)
                .map(|(item, (column, data_type))| {
                    stored_value(&value(item, inserted, context)?, (column, *data_type))
                })
                .collect::<Result<Vec<String>, Refusal>>()?;
            format!(
                "INSERT{} VALUES ({})",
                column_list(&listed),
                stored.join(", ")
            )
        }
        (kind, _) => {
            return Err(refused(
                "merge",
                format!(
                    "no rule converts {} in a WHEN {}MATCHED clause",
                    kind.unwrap_or("this action"),
                    if matched { "" } else { "NOT " }
                ),
            ));
        }
    };
    let when = match matched {
        true => "WHEN MATCHED",
        false => "WHEN NOT MATCHED",
    };
    Ok(format!("{when} THEN {then}"))
}

/// `SET column = value, ...` over `scope`, each value one the target's column holds as DuckDB does.
fn assignments(
    pairs: &[Value],
    table: &Table,
    scope: &Scope,
    context: Context<'_>,
) -> Result<String, Refusal> {
    let mut written: Vec<String> = Vec::new();
    for pair in pairs {
        let [column, assigned] = pair.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(refused(
                "set",
                "the assignment is no column and value".to_owned(),
            ));
        };
        let column = match node_kind(column) {
            Some(("identifier", identifier)) => object_name(identifier)?,
            _ => object_name(column)?,
        };
        let Some((_, data_type)) = table.columns.iter().find(|(name, _)| *name == column) else {
            return Err(refused(
                "set",
                format!("`{}` has no column `{column}`", table.name),
            ));
        };
        let stored = stored_value(&value(assigned, scope, context)?, (&column, *data_type))?;
        written.push(format!("{} = {stored}", quoted(&column)));
    }
    match written.is_empty() {
        true => Err(refused("set", "the statement assigns nothing".to_owned())),
        false => Ok(written.join(", ")),
    }
}

/// The columns `names` lists of `table`, with their types; every column where it lists none.
fn targets(table: &Table, names: &[String]) -> Result<Vec<(String, DuckdbType)>, Refusal> {
    if names.is_empty() {
        return Ok(table.columns.clone());
    }
    names.iter().map(|name| target(table, name)).collect()
}

/// The column `name` of `table`, with its type.
fn target(table: &Table, name: &str) -> Result<(String, DuckdbType), Refusal> {
    table
        .columns
        .iter()
        .find(|(column, _)| column == name)
        .cloned()
        .ok_or_else(|| refused("insert", format!("`{}` has no column `{name}`", table.name)))
}

/// ` (a, b)` for a column list, empty for none.
fn column_list(names: &[String]) -> String {
    match names.is_empty() {
        true => String::new(),
        false => {
            let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
            format!(" ({})", quoted_names.join(", "))
        }
    }
}

/// `source`, where it is not the statement's target, which both would then read under one name.
fn distinct_source<'a>(target: &Table, source: &'a Table) -> Result<&'a Table, Refusal> {
    match source.name == target.name {
        true => Err(refused(
            "from",
            format!(
                "the statement reads its target `{}` again under the same name",
                target.name
            ),
        )),
        false => Ok(source),
    }
}

/// A match condition as BigQuery SQL, which must be a BOOLEAN.
fn test_of(node: &Value, scope: &Scope, context: Context<'_>) -> Result<String, Refusal> {
    let test: Emitted = value(node, scope, context)?;
    match test.data_type {
        DuckdbType::Boolean => Ok(test.sql),
        other => Err(outside(
            "merge",
            format!(
                "the match condition is a {}, which BigQuery does not read as a test",
                other.name()
            ),
        )),
    }
}

/// `USING (a, b)` as the tree of `target.a = source.a AND target.b = source.b`, which the comparison rules then convert.
fn shared_columns(using: &Value, (target, source): (&Table, &Table)) -> Result<Value, Refusal> {
    let Some(("tuple", tuple)) = node_kind(using) else {
        return Err(refused("merge", "USING names no column list".to_owned()));
    };
    let read = |table: &str, column: &str| json!({"column": {"name": {"name": column}, "table": {"name": table}}});
    let mut test: Option<Value> = None;
    for column in list(understood(tuple, "tuple", &["expressions"])?, "expressions") {
        let Some(("column", column)) = node_kind(column) else {
            return Err(refused(
                "merge",
                "USING lists something other than a column".to_owned(),
            ));
        };
        let name = object_name(field(understood(column, "column", &["name"])?, "name"))?;
        let equal =
            json!({"eq": {"left": read(&target.name, &name), "right": read(&source.name, &name)}});
        test = Some(match test {
            None => equal,
            Some(before) => json!({"and": {"left": before, "right": equal}}),
        });
    }
    test.ok_or_else(|| refused("merge", "USING lists no column".to_owned()))
}
