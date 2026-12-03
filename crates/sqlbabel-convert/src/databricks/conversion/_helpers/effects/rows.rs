//! The rows an effect case inserts, updates, merges, deletes and truncates, as DuckDB writes them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, row_site, storable, stored,
};
use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::operators::boolean;
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::scope::{
    Columns, Relation as Read, Scope, column_read,
};
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    DEFAULT_KEYWORD, DEFAULT_KEYWORD_KIND, DELETE_KEYWORD, DML_RULE, INSERT_KEYWORD, KEYWORD_KIND,
    STAR_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// Whether `node` is the keyword `DEFAULT` in a value's place.
fn is_default(node: &Value) -> bool {
    node.as_object().is_some_and(serde_json::Map::is_empty)
        || node_kind(node).is_some_and(|(kind, _)| kind == DEFAULT_KEYWORD_KIND)
        || keyword(node) == Some(DEFAULT_KEYWORD)
}

/// The bare keyword `node` is, such as `DEFAULT` or `DELETE`.
fn keyword(node: &Value) -> Option<&str> {
    match node_kind(node) {
        Some((KEYWORD_KIND, payload)) => payload.get("this").and_then(Value::as_str),
        _ => None,
    }
}

/// A value of `data_type` that is no literal, to check a query's column against a target.
fn typed(data_type: DatabricksType) -> Emitted {
    Emitted {
        sql: String::new(),
        data_type,
        literal: None,
    }
}

/// The table an INSERT, UPDATE, DELETE, MERGE or TRUNCATE writes, which a transaction may write only through the catalog.
fn written_table(catalog: &Catalog, node: &Value, kind: &str) -> Result<Relation, Refusal> {
    let name = object_name(node)?;
    let relation = catalog.table(&name, kind)?.clone();
    catalog.writable(&relation, kind)?;
    Ok(relation)
}

/// `INSERT {INTO | OVERWRITE} [TABLE] t [(columns) | BY NAME] {VALUES ... | query}`; OVERWRITE replaces every row, as a DELETE then the INSERT.
pub(crate) fn insert(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let insert = understood(
        payload,
        "insert",
        &[
            "table",
            "columns",
            "values",
            "query",
            "overwrite",
            "table_keyword",
            "by_name",
        ],
    )?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(insert, "table"), "insert")?;
    let named: Vec<String> = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let mut targets: Vec<(String, DatabricksType)> = Vec::new();
    for column in &named {
        let found = relation.column(column)?;
        if targets.iter().any(|(existing, _)| *existing == found.name) {
            return Err(refused(
                "insert",
                format!("`{column}` is named twice, which Databricks rejects"),
            ));
        }
        targets.push((found.name.clone(), found.data_type));
    }
    if named.is_empty() {
        targets = relation.columns();
    }
    let table = quoted(&relation.name);
    let listed = match named.is_empty() {
        true => String::new(),
        false => {
            let names: Vec<String> = targets.iter().map(|(name, _)| quoted(name)).collect();
            format!(" ({})", names.join(", "))
        }
    };
    let by_name = flag(insert, "by_name");
    let variable_row = match by_name {
        true => None,
        false => variable_row(field(insert, "query"), catalog)?,
    };
    let rows = match (field(insert, "query"), list(insert, "values")) {
        (Value::Null, rows) if !by_name && !rows.is_empty() => {
            value_rows(rows, &targets, (catalog, log))?
        }
        (_, []) if let Some(row) = variable_row => {
            value_rows(&[Value::Array(row)], &targets, (catalog, log))?
        }
        (query, []) if !query.is_null() => {
            let (sql, selected) = defined_query(query, log, &catalog.readable())?;
            let matched: Vec<(String, DatabricksType)> = match by_name {
                true if named.is_empty() => by_name_targets(&selected, &relation)?,
                true => {
                    return Err(refused("insert", "BY NAME with a column list".to_owned()));
                }
                false => targets.clone(),
            };
            if selected.len() != matched.len() {
                return Err(refused(
                    "insert",
                    "the query selects another number of columns than the INSERT writes, which Databricks rejects"
                        .to_owned(),
                ));
            }
            for ((_, from), (_, to)) in selected.iter().zip(&matched) {
                stored(&typed(*from), *to)?;
            }
            match by_name {
                true => format!("BY NAME {sql}"),
                false => sql,
            }
        }
        _ => {
            return Err(refused(
                "insert",
                "no rule converts an INSERT of no rows or of both rows and a query".to_owned(),
            ));
        }
    };
    let head = format!("INSERT INTO {table}{listed} {rows}");
    Ok(match flag(insert, "overwrite") {
        true => format!("DELETE FROM {table}; {head}"),
        false => head,
    })
}

/// The values of `query` when it is a `SELECT value, ...` without FROM that reads a declared variable: one row, which Databricks stores as it stores a VALUES row; such a SELECT with any other clause is refused.
fn variable_row(query: &Value, catalog: &Catalog) -> Result<Option<Vec<Value>>, Refusal> {
    let Some(("select", payload)) = node_kind(query) else {
        return Ok(None);
    };
    let from = payload.get("from").unwrap_or(&Value::Null);
    if !from.is_null() || !names_variable(payload, catalog) {
        return Ok(None);
    }
    let select = understood(payload, "select", &["expressions"])?;
    let mut row: Vec<Value> = Vec::new();
    for item in list(select, "expressions") {
        row.push(match node_kind(item) {
            Some(("alias", alias)) => {
                field(understood(alias, "alias", &["this", "alias"])?, "this").clone()
            }
            _ => item.clone(),
        });
    }
    Ok(Some(row))
}

/// Whether `node` holds an unqualified column naming a declared variable.
fn names_variable(node: &Value, catalog: &Catalog) -> bool {
    match node {
        Value::Object(fields) => {
            let named = match node_kind(node) {
                Some(("column", column)) => {
                    understood(column, "column", &["name"]).is_ok_and(|column| {
                        identifier(field(column, "name"))
                            .is_ok_and(|name| catalog.variable(&name).is_some())
                    })
                }
                _ => false,
            };
            named || fields.values().any(|value| names_variable(value, catalog))
        }
        Value::Array(items) => items.iter().any(|item| names_variable(item, catalog)),
        _ => false,
    }
}

/// The table's columns a BY NAME query writes, one per column it selects, by name.
fn by_name_targets(
    selected: &Columns,
    relation: &Relation,
) -> Result<Vec<(String, DatabricksType)>, Refusal> {
    let mut targets: Vec<(String, DatabricksType)> = Vec::new();
    for (name, _) in selected {
        let column = relation.column(name)?;
        targets.push((column.name.clone(), column.data_type));
    }
    Ok(targets)
}

/// `VALUES (...), ...`, each value stored as its column's type; `DEFAULT` stores the column's default, NULL for a column without one, which Databricks also writes on a table without the column defaults feature, as its recording shows.
fn value_rows(
    rows: &[Value],
    targets: &[(String, DatabricksType)],
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let scope = Scope {
        reads_values: true,
        ..catalog.variable_scope()
    };
    let mut written: Vec<String> = Vec::new();
    for row in rows {
        let cells = row.as_array().map(Vec::as_slice).unwrap_or_default();
        if cells.len() != targets.len() {
            return Err(refused(
                "values",
                "a row of another number of values than the INSERT writes, which Databricks rejects"
                    .to_owned(),
            ));
        }
        let mut values: Vec<String> = Vec::new();
        for (cell, (_, target)) in cells.iter().zip(targets) {
            values.push(match is_default(cell) {
                true => DEFAULT_KEYWORD.to_owned(),
                false => stored(&expression(cell, row_site(&scope, log))?, *target)?,
            });
        }
        written.push(format!("({})", values.join(", ")));
    }
    match written.is_empty() {
        true => Err(refused("insert", "the INSERT has no rows".to_owned())),
        false => Ok(format!("VALUES {}", written.join(", "))),
    }
}

/// `DEFAULT`, on a table whose columns may have defaults.
fn defaulted(relation: &Relation) -> Result<String, Refusal> {
    match relation.defaults {
        true => Ok(DEFAULT_KEYWORD.to_owned()),
        false => Err(refused(
            "default_keyword",
            "no rule shows what Databricks writes for DEFAULT on a table without column defaults"
                .to_owned(),
        )),
    }
}

/// The scope reading `relation` by `name`: unqualified, or qualified when `qualified`, as several relations are; its rows are a table's, which Databricks evaluates expressions on.
fn reading(name: &str, columns: Columns) -> Scope {
    Scope {
        reads_values: true,
        ..Scope::reading(Some(name.to_owned()), columns)
    }
}

/// The name a statement calls its table by: its alias, or its own name.
fn alias_or_name(node: &Value, name: &str) -> Result<String, Refusal> {
    let table = match node_kind(node) {
        Some(("table", payload)) => payload,
        _ => node,
    };
    match table.get("alias").filter(|alias| !alias.is_null()) {
        Some(alias) => identifier(alias),
        None => Ok(name.to_owned()),
    }
}

/// A `WHERE` condition read over `scope`.
fn filter(
    payload: &serde_json::Map<String, Value>,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    match payload
        .get("where_clause")
        .filter(|clause| !clause.is_null())
    {
        None => Ok(String::new()),
        Some(clause) => {
            let clause = understood(clause, "where", &["this"])?;
            let condition = expression(field(clause, "this"), row_site(scope, log))?;
            Ok(format!(" WHERE {}", boolean(&condition, "where")?))
        }
    }
}

/// `UPDATE t [alias] SET c = value | DEFAULT, ... [WHERE condition]`, each value read from the row before the update.
pub(crate) fn update(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let update = understood(payload, "update", &["table", "set", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(update, "table"), "update")?;
    let called = alias_or_name(field(update, "table"), &relation.name)?;
    let scope = reading(&called, relation.columns());
    let mut assignments: Vec<String> = Vec::new();
    for pair in list(update, "set") {
        let [target, assigned] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("set", "no rule reads this assignment".to_owned()));
        };
        let target = identifier(target)?;
        let column = match target.split_once('.') {
            None => target.as_str(),
            Some((qualifier, column)) if qualifier.eq_ignore_ascii_case(&called) => column,
            Some(_) => {
                return Err(refused(
                    "set",
                    format!("`{target}` names no column of the table updated"),
                ));
            }
        };
        let column = relation.column(column)?;
        let written = match is_default(assigned) {
            true => defaulted(&relation)?,
            false => stored(
                &expression(assigned, row_site(&scope, log))?,
                column.data_type,
            )?,
        };
        assignments.push(format!("{} = {written}", quoted(&column.name)));
    }
    if assignments.is_empty() {
        return Err(refused("update", "the UPDATE sets nothing".to_owned()));
    }
    Ok(format!(
        "UPDATE {} SET {}{}",
        quoted(&relation.name),
        assignments.join(", "),
        filter(update, &scope, log)?
    ))
}

/// `DELETE FROM t [alias] [WHERE condition]`.
pub(crate) fn delete(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let delete = understood(
        payload,
        "delete",
        &["table", "alias", "alias_explicit_as", "where_clause"],
    )?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(delete, "table"), "delete")?;
    let called = match field(delete, "alias") {
        Value::Null => relation.name.clone(),
        alias => identifier(alias)?,
    };
    let scope = reading(&called, relation.columns());
    Ok(format!(
        "DELETE FROM {}{}",
        quoted(&relation.name),
        filter(delete, &scope, log)?
    ))
}

/// `TRUNCATE TABLE t`.
pub(crate) fn truncate(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let truncate = understood(payload, "truncate", &["table", "target"])?;
    let _rule = log.rule(DML_RULE);
    if field(truncate, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule converts TRUNCATE of anything but a table".to_owned(),
        ));
    }
    catalog.outside_transaction("truncate")?;
    let relation = written_table(catalog, field(truncate, "table"), "truncate")?;
    Ok(format!("TRUNCATE {}", quoted(&relation.name)))
}

/// The scope of a MERGE clause: both relations read qualified, the columns of a relation the clause may not read left out, so naming one is refused. A source column may read an expression when the source is `derived`: a subquery or a view.
fn merge_scope(
    target: (&str, &Columns),
    source: (&str, &Columns, bool),
    reads: (bool, bool),
) -> Scope {
    let (source, derived) = ((source.0, source.1), source.2);
    let mut scope = Scope {
        reads_values: true,
        derived: derived && reads.1,
        ..Scope::default()
    };
    for ((name, columns), readable) in [(target, reads.0), (source, reads.1)] {
        let columns: Columns = match readable {
            true => columns.clone(),
            false => Vec::new(),
        };
        scope
            .visible
            .extend(columns.iter().map(|(column, data_type)| {
                (column.clone(), column_read(Some(name), column, *data_type))
            }));
        scope.relations.push(Read {
            name: Some(name.to_owned()),
            columns,
        });
    }
    scope
}

/// `MERGE INTO t [alias] USING source [alias] ON condition WHEN ...`, each clause reading the relations Databricks lets it read: a matched clause both, a not-matched one the source, a not-matched-by-source one the target.
pub(crate) fn merge(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let merge = understood(payload, "merge", &["this", "using", "on", "whens"])?;
    let _rule = log.rule(DML_RULE);
    let relation = written_table(catalog, field(merge, "this"), "merge")?;
    let target_name = alias_or_name(field(merge, "this"), &relation.name)?;
    let target_columns = relation.columns();
    let (source_name, source_sql, source_columns) =
        merge_source(field(merge, "using"), (catalog, log))?;
    if source_name.eq_ignore_ascii_case(&target_name) {
        return Err(refused(
            "merge",
            "the target and the source go by one name".to_owned(),
        ));
    }
    let derived = match node_kind(field(merge, "using")) {
        Some(("table", _)) => catalog.relation(&object_name(field(merge, "using"))?)?.view,
        _ => true,
    };
    let target = (target_name.as_str(), &target_columns);
    let source = (source_name.as_str(), &source_columns, derived);
    let both = merge_scope(target, source, (true, true));
    let on = expression(field(merge, "on"), row_site(&both, log))?;
    let mut sql = format!("MERGE INTO {}", quoted(&relation.name));
    if target_name != relation.name {
        sql.push_str(&format!(" AS {}", quoted(&target_name)));
    }
    sql.push_str(&format!(
        " USING {source_sql} ON {}",
        boolean(&on, "merge")?
    ));
    let whens = field(merge, "whens")
        .pointer("/whens/expressions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if whens.is_empty() {
        return Err(refused("merge", "the MERGE has no WHEN clause".to_owned()));
    }
    for when in whens {
        let Some(("when", when)) = node_kind(when) else {
            return Err(refused(
                "merge",
                "no rule reads this WHEN clause".to_owned(),
            ));
        };
        let when = understood(when, "when", &["matched", "source", "condition", "then"])?;
        let truth = |name: &str| {
            when.get(name)
                .and_then(|value| value.pointer("/boolean/value"))
                .and_then(Value::as_bool)
                == Some(true)
        };
        let (matched, by_source) = (truth("matched"), truth("source"));
        let (keyword, scope) = match (matched, by_source) {
            (true, _) => ("WHEN MATCHED", both.clone()),
            (false, false) => (
                "WHEN NOT MATCHED",
                merge_scope(target, source, (false, true)),
            ),
            (false, true) => (
                "WHEN NOT MATCHED BY SOURCE",
                merge_scope(target, source, (true, false)),
            ),
        };
        sql.push_str(&format!(" {keyword}"));
        if let Some(condition) = when
            .get("condition")
            .filter(|condition| !condition.is_null())
        {
            let condition = expression(condition, row_site(&scope, log))?;
            sql.push_str(&format!(" AND {}", boolean(&condition, "merge")?));
        }
        let action = merge_action(
            field(when, "then"),
            (&relation, &target_name, &source_columns),
            (&scope, !matched && !by_source, log),
        )?;
        sql.push_str(&format!(" THEN {action}"));
    }
    Ok(sql)
}

/// The source of a MERGE: a table the case defined or an aliased subquery, its name, DuckDB SQL and columns.
fn merge_source(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(String, String, Columns), Refusal> {
    match node_kind(node) {
        Some(("table", _)) => {
            let name = object_name(node)?;
            let relation = catalog.relation(&name)?;
            let called = alias_or_name(node, &relation.name)?;
            let sql = match called == relation.name {
                true => quoted(&relation.name),
                false => format!("{} AS {}", quoted(&relation.name), quoted(&called)),
            };
            Ok((called, sql, relation.columns()))
        }
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as"],
            )?;
            let alias = match field(subquery, "alias") {
                Value::Null => {
                    return Err(refused(
                        "merge",
                        "no rule converts a MERGE source subquery without an alias".to_owned(),
                    ));
                }
                alias => identifier(alias)?,
            };
            let (sql, columns) = defined_query(field(subquery, "this"), log, &catalog.readable())?;
            Ok((
                alias.clone(),
                format!("({sql}) AS {}", quoted(&alias)),
                columns,
            ))
        }
        _ => Err(refused(
            "merge",
            "no rule converts a MERGE source other than a table or a subquery".to_owned(),
        )),
    }
}

/// One clause's action: `DELETE`, `UPDATE SET c = value, ... | *`, or `INSERT (columns) VALUES (values) | *`, an insert only where `inserts`.
fn merge_action(
    then: &Value,
    (relation, called, source): (&Relation, &str, &Columns),
    (scope, inserts, log): (&Scope, bool, &ProvenanceLog),
) -> Result<String, Refusal> {
    let unread = || refused("merge", "no rule converts this MERGE action".to_owned());
    if keyword(then) == Some(DELETE_KEYWORD) {
        return match inserts {
            true => Err(unread()),
            false => Ok("DELETE".to_owned()),
        };
    }
    let Some(("tuple", tuple)) = node_kind(then) else {
        return Err(unread());
    };
    let parts = list(understood(tuple, "tuple", &["expressions"])?, "expressions");
    let verb = parts
        .first()
        .and_then(|part| part.pointer("/var/this"))
        .and_then(Value::as_str);
    let starred = |part: &Value| node_kind(part).is_some_and(|(kind, _)| kind == STAR_KIND);
    match (verb, &parts[1..], inserts) {
        (Some("UPDATE" | "INSERT"), [star], _) if starred(star) => {
            let same = source.len() == relation.columns.len()
                && source
                    .iter()
                    .zip(&relation.columns)
                    .all(|((name, data_type), column)| {
                        name.eq_ignore_ascii_case(&column.name)
                            && storable(&typed(*data_type), column.data_type)
                    });
            match (same, verb == Some(INSERT_KEYWORD)) {
                (false, _) => Err(refused(
                    "merge",
                    "no rule converts `*` unless the source has the target's columns in order"
                        .to_owned(),
                )),
                (true, true) if inserts => Ok("INSERT *".to_owned()),
                (true, false) if !inserts => Ok("UPDATE SET *".to_owned()),
                _ => Err(unread()),
            }
        }
        (Some("UPDATE"), [assignments], false) => {
            let Some(("tuple", assignments)) = node_kind(assignments) else {
                return Err(unread());
            };
            let mut written: Vec<String> = Vec::new();
            for assignment in list(
                understood(assignments, "tuple", &["expressions"])?,
                "expressions",
            ) {
                let Some(("eq", pair)) = node_kind(assignment) else {
                    return Err(unread());
                };
                let pair = understood(pair, "eq", &["left", "right"])?;
                let column = target_column(field(pair, "left"), (relation, called))?;
                let assigned = field(pair, "right");
                let value = match is_default(assigned) {
                    true => defaulted(relation)?,
                    false => stored(&expression(assigned, row_site(scope, log))?, column.1)?,
                };
                written.push(format!("{} = {value}", quoted(&column.0)));
            }
            Ok(format!("UPDATE SET {}", written.join(", ")))
        }
        (Some("INSERT"), [columns, values], true) => {
            let (Some(("tuple", columns)), Some(("tuple", values))) =
                (node_kind(columns), node_kind(values))
            else {
                return Err(unread());
            };
            let columns = list(
                understood(columns, "tuple", &["expressions"])?,
                "expressions",
            );
            let values = list(
                understood(values, "tuple", &["expressions"])?,
                "expressions",
            );
            if columns.len() != values.len() || columns.is_empty() {
                return Err(unread());
            }
            let (mut names, mut written): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
            for (column, assigned) in columns.iter().zip(values) {
                let column = target_column(column, (relation, called))?;
                written.push(match is_default(assigned) {
                    true => defaulted(relation)?,
                    false => stored(&expression(assigned, row_site(scope, log))?, column.1)?,
                });
                names.push(quoted(&column.0));
            }
            Ok(format!(
                "INSERT ({}) VALUES ({})",
                names.join(", "),
                written.join(", ")
            ))
        }
        _ => Err(unread()),
    }
}

/// The target column a MERGE assignment or insert names, unqualified or qualified by the name the MERGE calls the target.
fn target_column(
    node: &Value,
    (relation, called): (&Relation, &str),
) -> Result<(String, DatabricksType), Refusal> {
    let Some(("column", column)) = node_kind(node) else {
        return Err(refused("merge", "the MERGE assigns no column".to_owned()));
    };
    let column = understood(column, "column", &["name", "table"])?;
    if let Value::Object(_) = field(column, "table") {
        let qualifier = identifier(field(column, "table"))?;
        if !qualifier.eq_ignore_ascii_case(called) {
            return Err(refused(
                "merge",
                format!("`{qualifier}` names no target the MERGE assigns"),
            ));
        }
    }
    let found = relation.column(&identifier(field(column, "name"))?)?;
    Ok((found.name.clone(), found.data_type))
}
