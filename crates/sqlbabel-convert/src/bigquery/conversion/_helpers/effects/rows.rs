//! INSERT, UPDATE, DELETE, MERGE and TRUNCATE TABLE of a table the case made, each as DuckDB SQL.

use serde_json::{Value, json};
use sqlbabel_blocks::blocks::main::merge_match_guard::merge_match_guard;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::catalog::{
    Catalog, Column, Limit, Name, Relation, relation_name, written,
};
use crate::bigquery::conversion::_helpers::effects::statements::{assigned, constant, plain};
use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::queries::query::query_over;
use crate::bigquery::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{DML_RULE, DOUBLE_ZERO, NUMERIC_COLUMN_SCALE};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The DuckDB SQL of an INSERT, UPDATE, DELETE, MERGE or TRUNCATE TABLE statement.
pub(crate) fn rows_statement(
    kind: &str,
    payload: &Value,
    catalog: &Catalog,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let _rule = log.rule(DML_RULE);
    match kind {
        "insert" => insert(payload, catalog, log),
        "update" => update(payload, catalog, log),
        "delete" => delete(payload, catalog, log),
        "merge" => merge(payload, catalog, log),
        _ => truncate(payload, catalog),
    }
}

/// The expressions of a `tuple` node.
pub(crate) fn tuple(node: &Value) -> Option<&[Value]> {
    node.pointer("/tuple/expressions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
}

/// The word a `var` node holds, such as `DELETE`.
pub(crate) fn word(node: &Value) -> Option<&str> {
    node.pointer("/var/this").and_then(Value::as_str)
}

/// `INSERT [INTO] t [(columns)] VALUES (...), ...` or `... query`, each value stored as BigQuery assigns it to its column.
fn insert(payload: &Value, catalog: &Catalog, log: &ProvenanceLog) -> Result<String, Refusal> {
    let insert = understood(
        payload,
        "insert",
        &["table", "columns", "values", "query", "no_into"],
    )?;
    let name = relation_name(field(insert, "table"), catalog)?;
    let table = catalog.table(&name)?;
    let named = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<Vec<String>, Refusal>>()?;
    let targets = targets(&named, table)?;
    let names: Vec<String> = targets.iter().map(|column| quoted(&column.name)).collect();
    let head = format!("INSERT INTO {} ({})", written(&name), names.join(", "));
    match (list(insert, "values"), field(insert, "query")) {
        (rows @ [_, ..], Value::Null) => {
            let mut written_rows: Vec<String> = Vec::with_capacity(rows.len());
            for row in rows {
                let cells = row.as_array().map(Vec::as_slice).unwrap_or_default();
                if cells.len() != targets.len() {
                    return Err(outside(
                        "insert",
                        format!(
                            "a row of {} values for {} columns, which BigQuery rejects",
                            cells.len(),
                            targets.len()
                        ),
                    ));
                }
                let values = cells
                    .iter()
                    .zip(&targets)
                    .map(|(cell, column)| {
                        let value = constant(cell, &catalog.functions, log)?;
                        Ok(stored(&into_column(&value, column, "insert")?))
                    })
                    .collect::<Result<Vec<String>, Refusal>>()?;
                written_rows.push(format!("({})", values.join(", ")));
            }
            Ok(format!("{head} VALUES {}", written_rows.join(", ")))
        }
        ([], query @ Value::Object(_)) => {
            let query = positional(query);
            let (sql, columns) =
                query_over(&query, (&catalog.readable(), &catalog.functions, &[]), log)?;
            Ok(format!(
                "{head} {}",
                stored_query(&sql, &columns, &targets)?
            ))
        }
        _ => Err(refused(
            "insert",
            "no rule converts an INSERT without VALUES or a query".to_owned(),
        )),
    }
}

/// The columns an INSERT names, each once, or every column in order where it names none.
fn targets<'a>(named: &[String], table: &'a Relation) -> Result<Vec<&'a Column>, Refusal> {
    if named.is_empty() {
        return Ok(table.columns.iter().collect());
    }
    let mut found: Vec<&Column> = Vec::with_capacity(named.len());
    for wanted in named {
        let Some(column) = table.column(wanted) else {
            return Err(outside(
                "insert",
                format!("`{wanted}` is no column of `{}`", table.name),
            ));
        };
        if found.iter().any(|seen| seen.name == column.name) {
            return Err(outside(
                "insert",
                format!("the INSERT names `{wanted}` twice, which BigQuery rejects"),
            ));
        }
        found.push(column);
    }
    Ok(found)
}

/// A query's rows as the INSERT stores them: the query itself where each column has its target's type, else its columns read by position and widened as BigQuery widens them.
fn stored_query(sql: &str, columns: &Columns, targets: &[&Column]) -> Result<String, Refusal> {
    if columns.len() != targets.len() {
        return Err(outside(
            "insert",
            format!(
                "a query of {} columns for {} columns, which BigQuery rejects",
                columns.len(),
                targets.len()
            ),
        ));
    }
    let mut exact = true;
    let mut values: Vec<String> = Vec::with_capacity(columns.len());
    let mut names: Vec<String> = Vec::with_capacity(columns.len());
    for (position, ((_, data_type), column)) in columns.iter().zip(targets).enumerate() {
        let read = quoted(&format!("_{}", position + 1));
        let value = Emitted {
            sql: read.clone(),
            data_type: *data_type,
            constant: None,
        };
        values.push(into_column(&value, column, "insert")?.sql);
        exact &= (*data_type == column.data_type && *data_type != BigqueryType::Float64)
            || *data_type == BigqueryType::Null;
        names.push(read);
    }
    match exact {
        true => Ok(sql.to_owned()),
        false => Ok(format!(
            "SELECT {} FROM ({sql}) AS \"_q\"({})",
            values.join(", "),
            names.join(", ")
        )),
    }
}

/// A table node's name and the name the statement reads it by, its alias or its own name.
fn aliased(node: &Value, catalog: &Catalog) -> Result<(Name, String), Refusal> {
    let mut table = node.clone();
    let alias = table.as_object_mut().and_then(|object| {
        object.remove("alias_explicit_as");
        object.remove("alias")
    });
    let name = relation_name(&table, catalog)?;
    let qualifier = match alias {
        None | Some(Value::Null) => name.1.clone(),
        Some(alias) => identifier(&alias)?,
    };
    Ok((name, qualifier))
}

/// An INSERT's query with each select item of its own block that has no name aliased `f{index}_`: INSERT reads the items by position, so their names are unread.
fn positional(query: &Value) -> Value {
    let mut query = query.clone();
    if let Some(items) = query
        .pointer_mut("/select/expressions")
        .and_then(Value::as_array_mut)
    {
        for (index, item) in items.iter_mut().enumerate() {
            if !matches!(node_kind(item), Some(("alias" | "column" | "star", _))) {
                *item = json!({ "alias": { "this": item.clone(), "alias": { "name": format!("f{index}_") } } });
            }
        }
    }
    query
}

/// The scope of a statement reading one table: its columns, read unqualified.
fn one_table(table: &Relation, qualifier: String, catalog: &Catalog) -> Scope {
    Scope {
        columns: plain(&table.columns),
        qualifier: Some(qualifier),
        relations: catalog.readable(),
        functions: catalog.functions.clone(),
        ..Scope::default()
    }
}

/// The scope of a statement reading a target and a source table, each column read qualified.
fn two_tables(
    (target, target_name): (&Relation, &str),
    (source, source_name): (&Relation, &str),
    catalog: &Catalog,
) -> Result<Scope, Refusal> {
    if target_name.eq_ignore_ascii_case(source_name) {
        return Err(refused(
            "merge",
            format!("the target and the source are both read as `{target_name}`"),
        ));
    }
    Ok(Scope {
        tables: vec![
            (target_name.to_owned(), plain(&target.columns)),
            (source_name.to_owned(), plain(&source.columns)),
        ],
        relations: catalog.readable(),
        functions: catalog.functions.clone(),
        ..Scope::default()
    })
}

/// The WHERE condition BigQuery requires of an UPDATE or DELETE.
fn required_where<'a>(payload: &'a Payload, kind: &str) -> Result<&'a Value, Refusal> {
    match field(payload, "where_clause") {
        Value::Null => Err(outside(
            kind,
            format!("BigQuery requires a WHERE clause on {kind}"),
        )),
        node => Ok(field(understood(node, "where", &["this"])?, "this")),
    }
}

/// A BOOL condition as DuckDB SQL.
fn condition(node: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let value = expression(node, site)?;
    match value.data_type {
        BigqueryType::Bool | BigqueryType::Null => Ok(value.sql),
        other => Err(outside(
            "condition",
            format!("BigQuery takes a BOOL condition, not {}", other.name()),
        )),
    }
}

/// `column = value` of an UPDATE, the value stored as BigQuery assigns it to the column.
fn set_one(
    target: &str,
    value: &Value,
    table: &Relation,
    site: Site<'_>,
) -> Result<(String, String), Refusal> {
    let Some(column) = table.column(target) else {
        return Err(outside(
            "update",
            format!("`{target}` is no column of `{}`", table.name),
        ));
    };
    let value = expression(value, site)?;
    let value = into_column(&value, column, "update")?;
    Ok((
        column.name.clone(),
        format!("{} = {}", quoted(&column.name), stored(&value)),
    ))
}

/// Each `column = value` pair, each column once.
fn assignments(pairs: Vec<(String, String)>) -> Result<String, Refusal> {
    let mut seen: Vec<&str> = Vec::with_capacity(pairs.len());
    for (column, _) in &pairs {
        if seen.contains(&column.as_str()) {
            return Err(outside(
                "update",
                format!("`{column}` is set twice, which BigQuery rejects"),
            ));
        }
        seen.push(column);
    }
    let written: Vec<&str> = pairs.iter().map(|(_, sql)| sql.as_str()).collect();
    Ok(written.join(", "))
}

/// `UPDATE t SET ... WHERE condition`; with `FROM source`, a DuckDB MERGE, which raises as BigQuery does where a target row matches several source rows.
fn update(payload: &Value, catalog: &Catalog, log: &ProvenanceLog) -> Result<String, Refusal> {
    let update = understood(
        payload,
        "update",
        &["table", "set", "from_clause", "where_clause"],
    )?;
    let (name, qualifier) = aliased(field(update, "table"), catalog)?;
    let table = catalog.table(&name)?;
    let filter = required_where(update, "update")?;
    let source = match field(update, "from_clause") {
        Value::Null => None,
        from => {
            let from = understood(from, "from", &["expressions"])?;
            let [source] = list(from, "expressions") else {
                return Err(one_source());
            };
            match node_kind(source) {
                Some(("table", source)) => Some(aliased(source, catalog)?),
                _ => return Err(one_source()),
            }
        }
    };
    let set = |site: Site<'_>| -> Result<String, Refusal> {
        let pairs = list(update, "set")
            .iter()
            .map(|pair| {
                let [target, value] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
                    return Err(refused(
                        "update",
                        "a SET item is no column and value".to_owned(),
                    ));
                };
                set_one(&identifier(target)?, value, table, site)
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        assignments(pairs)
    };
    match source {
        None => {
            let scope = one_table(table, qualifier, catalog);
            let site = Site {
                log,
                scope: &scope,
                outputs: false,
            };
            Ok(format!(
                "UPDATE {} SET {} WHERE {}",
                written(&name),
                set(site)?,
                condition(filter, site)?
            ))
        }
        Some((source_name, source_qualifier)) => {
            let source = catalog.find(&source_name)?.ok_or_else(|| {
                outside(
                    "update",
                    format!("`{}` is no table the case made", source_name.1),
                )
            })?;
            let scope = two_tables((table, &qualifier), (source, &source_qualifier), catalog)?;
            let site = Site {
                log,
                scope: &scope,
                outputs: false,
            };
            let target = format!("{} AS {}", written(&name), quoted(&qualifier));
            let source = format!("{} AS {}", written(&source_name), quoted(&source_qualifier));
            let on = condition(filter, site)?;
            let guard = merge_match_guard(
                (&target, &quoted(&qualifier), names(table)),
                &source,
                (&on, None),
                log,
            )
            .map_err(|reason| refused("update", reason.to_owned()))?;
            Ok(format!(
                "MERGE INTO {target} USING {source} ON ({on}) AND {guard} WHEN MATCHED THEN UPDATE SET {}",
                set(site)?
            ))
        }
    }
}

fn one_source() -> Refusal {
    refused(
        "update",
        "no rule converts UPDATE ... FROM other than one table".to_owned(),
    )
}

/// `DELETE [FROM] t [alias] WHERE condition`.
fn delete(payload: &Value, catalog: &Catalog, log: &ProvenanceLog) -> Result<String, Refusal> {
    let delete = understood(payload, "delete", &["table", "where_clause", "no_from"])?;
    let (name, qualifier) = aliased(field(delete, "table"), catalog)?;
    let table = catalog.table(&name)?;
    let scope = one_table(table, qualifier, catalog);
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let filter = condition(required_where(delete, "delete")?, site)?;
    Ok(format!("DELETE FROM {} WHERE {filter}", written(&name)))
}

/// `TRUNCATE TABLE t`.
fn truncate(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let truncate = understood(payload, "truncate", &["target", "table"])?;
    if field(truncate, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule truncates anything but a table".to_owned(),
        ));
    }
    let name = relation_name(field(truncate, "table"), catalog)?;
    catalog.table(&name)?;
    Ok(format!("TRUNCATE {}", written(&name)))
}

/// `MERGE [INTO] t [alias] USING source [alias] ON condition WHEN ...`, the source a table the case made. BigQuery raises where a MERGE with a MATCHED clause that updates would update or delete a target row that several source rows match; DuckDB 2.0.1 applies every match, so a guard in the ON condition raises there instead.
fn merge(payload: &Value, catalog: &Catalog, log: &ProvenanceLog) -> Result<String, Refusal> {
    let merge = understood(
        payload,
        "merge",
        &["this", "using", "on", "whens", "no_into"],
    )?;
    let read = |node: &Value| -> Result<(Name, String), Refusal> {
        match node_kind(node) {
            Some(("table", table)) => aliased(table, catalog),
            _ => Err(refused(
                "merge",
                "no rule converts a MERGE target or source other than a table".to_owned(),
            )),
        }
    };
    let (name, qualifier) = read(field(merge, "this"))?;
    let (source_name, source_qualifier) = read(field(merge, "using"))?;
    let table = catalog.table(&name)?;
    let source = catalog.find(&source_name)?.ok_or_else(|| {
        outside(
            "merge",
            format!("`{}` is no table the case made", source_name.1),
        )
    })?;
    let scope = two_tables((table, &qualifier), (source, &source_qualifier), catalog)?;
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let on = condition(field(merge, "on"), site)?;
    let whens = match node_kind(field(merge, "whens")) {
        Some(("whens", whens)) => {
            list(understood(whens, "whens", &["expressions"])?, "expressions")
        }
        _ => &[],
    };
    if whens.is_empty() {
        return Err(refused("merge", "the MERGE has no WHEN clause".to_owned()));
    }
    let (clauses, matched): (Vec<String>, Vec<Option<Matched>>) = whens
        .iter()
        .map(|when| when_clause(when, (table, (source, &source_qualifier)), site))
        .collect::<Result<Vec<_>, Refusal>>()?
        .into_iter()
        .unzip();
    let matched: Vec<Matched> = matched.into_iter().flatten().collect();
    let target = format!("{} AS {}", written(&name), quoted(&qualifier));
    let source = format!("{} AS {}", written(&source_name), quoted(&source_qualifier));
    let on = match matched.iter().any(|(_, updates)| *updates) {
        true => {
            // A match is acted on where any MATCHED clause holds for it; every match where one has no condition.
            let conditions: Option<Vec<&str>> = matched
                .iter()
                .map(|(condition, _)| condition.as_deref())
                .collect();
            let counted = conditions.map(|conditions| {
                conditions
                    .iter()
                    .map(|condition| format!("({condition})"))
                    .collect::<Vec<_>>()
                    .join(" OR ")
            });
            let guard = merge_match_guard(
                (&target, &quoted(&qualifier), names(table)),
                &source,
                (&on, counted.as_deref()),
                site.log,
            )
            .map_err(|reason| refused("merge", reason.to_owned()))?;
            format!("({on}) AND {guard}")
        }
        false => on,
    };
    Ok(format!(
        "MERGE INTO {target} USING {source} ON {on} {}",
        clauses.join(" ")
    ))
}

/// A `MATCHED` clause's condition, `None` for none, and whether it updates rather than deletes.
type Matched = (Option<String>, bool);

/// The names of `table`'s columns.
fn names(table: &Relation) -> impl Iterator<Item = &str> {
    table.columns.iter().map(|column| column.name.as_str())
}

/// One `WHEN [NOT] MATCHED [BY SOURCE] [AND condition] THEN action` clause: UPDATE or DELETE of a matched or unmatched target row, INSERT of an unmatched source row. With it, for a `MATCHED` clause, its condition and whether it updates.
fn when_clause(
    node: &Value,
    (table, (source, source_name)): (&Relation, (&Relation, &str)),
    site: Site<'_>,
) -> Result<(String, Option<Matched>), Refusal> {
    let Some(("when", when)) = node_kind(node) else {
        return Err(refused(
            "merge",
            "a WHEN clause is no single node".to_owned(),
        ));
    };
    let when = understood(when, "when", &["matched", "source", "condition", "then"])?;
    let holds =
        |name: &str| field(when, name).pointer("/boolean/value") == Some(&Value::Bool(true));
    let (head, inserts) = match (holds("matched"), holds("source")) {
        (true, false) => ("WHEN MATCHED", false),
        (false, false) => ("WHEN NOT MATCHED", true),
        (false, true) => ("WHEN NOT MATCHED BY SOURCE", false),
        (true, true) => {
            return Err(outside(
                "merge",
                "a clause both MATCHED and NOT MATCHED BY SOURCE".to_owned(),
            ));
        }
    };
    let test = match field(when, "condition") {
        Value::Null => None,
        node => Some(condition(node, site)?),
    };
    let and = test
        .as_ref()
        .map(|test| format!(" AND {test}"))
        .unwrap_or_default();
    let then = field(when, "then");
    let mut parts = tuple(then).unwrap_or_default().iter();
    let verb = word(then).or_else(|| parts.next().and_then(word));
    let rest: Vec<&Value> = parts.collect();
    let action = match (verb, rest.as_slice(), inserts) {
        (Some("DELETE"), [], false) => "DELETE".to_owned(),
        (Some("UPDATE"), [pairs], false) => {
            let pairs = tuple(pairs)
                .unwrap_or_default()
                .iter()
                .map(|pair| {
                    let Some(("eq", eq)) = node_kind(pair) else {
                        return Err(refused(
                            "merge",
                            "an UPDATE item is no `column = value`".to_owned(),
                        ));
                    };
                    let eq = understood(eq, "eq", &["left", "right"])?;
                    let target = match node_kind(field(eq, "left")) {
                        Some(("column", column)) => {
                            let column = understood(column, "column", &["name"])?;
                            identifier(field(column, "name"))?
                        }
                        _ => {
                            return Err(refused(
                                "merge",
                                "an UPDATE item sets no unqualified column".to_owned(),
                            ));
                        }
                    };
                    set_one(&target, field(eq, "right"), table, site)
                })
                .collect::<Result<Vec<_>, Refusal>>()?;
            format!("UPDATE SET {}", assignments(pairs)?)
        }
        (Some("INSERT"), [columns, values], true) => {
            let named = tuple(columns)
                .unwrap_or_default()
                .iter()
                .map(|column| match node_kind(column) {
                    Some(("column", column)) => {
                        let column = understood(column, "column", &["name"])?;
                        identifier(field(column, "name"))
                    }
                    _ => Err(refused("merge", "an INSERT names no column".to_owned())),
                })
                .collect::<Result<Vec<String>, Refusal>>()?;
            let targets = targets(&named, table)?;
            let values = tuple(values).unwrap_or_default();
            inserted(&targets, values.iter().map(|value| expression(value, site)))?
        }
        (Some("INSERT"), [row], true) if row.get("star").is_some() => {
            let targets: Vec<&Column> = table.columns.iter().collect();
            let values = source.columns.iter().map(|column| {
                Ok(Emitted {
                    sql: format!("{}.{}", quoted(source_name), quoted(&column.name)),
                    data_type: column.data_type,
                    constant: None,
                })
            });
            inserted(&targets, values)?
        }
        _ => {
            return Err(refused(
                "merge",
                "no rule converts this WHEN clause's action".to_owned(),
            ));
        }
    };
    let matched = (head == "WHEN MATCHED").then(|| (test, action.starts_with("UPDATE")));
    Ok((format!("{head}{and} THEN {action}"), matched))
}

/// `INSERT (columns) VALUES (values)` of a MERGE, each value stored as BigQuery assigns it to its column.
fn inserted(
    targets: &[&Column],
    values: impl Iterator<Item = Result<Emitted, Refusal>>,
) -> Result<String, Refusal> {
    let values: Vec<Emitted> = values.collect::<Result<_, _>>()?;
    if values.len() != targets.len() {
        return Err(outside(
            "merge",
            format!(
                "an INSERT of {} values for {} columns, which BigQuery rejects",
                values.len(),
                targets.len()
            ),
        ));
    }
    let written_values = values
        .iter()
        .zip(targets)
        .map(|(value, column)| Ok(stored(&into_column(value, column, "merge")?)))
        .collect::<Result<Vec<String>, Refusal>>()?;
    let names: Vec<String> = targets.iter().map(|column| quoted(&column.name)).collect();
    Ok(format!(
        "INSERT ({}) VALUES ({})",
        names.join(", "),
        written_values.join(", ")
    ))
}

/// `value` as `column` receives it: assigned, then, for a NUMERIC(P, S) column, rounded to S places half away from zero as BigQuery rounds it, which DuckDB's cast to a smaller scale does; an INT64 or NULL constant needs no rounding. The column's CHECK then bounds the digits.
fn into_column(value: &Emitted, column: &Column, what: &str) -> Result<Emitted, Refusal> {
    let value = assigned(value, column.data_type, what)?;
    if column.data_type == BigqueryType::Float64 {
        return Ok(unsigned_zero(value));
    }
    match (column.limit, &value.constant) {
        (Some(Limit::Digits { scale, .. }), _)
            if scale < NUMERIC_COLUMN_SCALE
                && !matches!(value.constant, Some(Constant::Int(_) | Constant::Null)) =>
        {
            Ok(Emitted {
                sql: format!(
                    "CAST(CAST({} AS DECIMAL(38, {scale})) AS DECIMAL(38, 9))",
                    value.sql
                ),
                data_type: value.data_type,
                constant: None,
            })
        }
        _ => Ok(value),
    }
}

/// A FLOAT64 value as BigQuery stores it in a column, -0.0 as 0.0: its query results keep the sign, its tables do not, and DuckDB's do. Adding 0.0 clears the sign and leaves every other value, NaN and infinities included; a constant needs no addition, and -0.0 is written as 0.0.
fn unsigned_zero(value: Emitted) -> Emitted {
    match value.constant {
        Some(Constant::Float(number)) if number == DOUBLE_ZERO && number.is_sign_negative() => {
            Emitted {
                sql: "0.0".to_owned(),
                data_type: value.data_type,
                constant: Some(Constant::Float(0.0)),
            }
        }
        Some(Constant::Float(_) | Constant::Null) => value,
        _ => Emitted {
            sql: format!("({} + 0.0)", value.sql),
            data_type: value.data_type,
            constant: None,
        },
    }
}

/// A value as a column of its type stores it: an INT64 or NULL constant bare, as DuckDB stores either exactly into the column; anything else as converted.
fn stored(value: &Emitted) -> String {
    match &value.constant {
        Some(Constant::Int(number)) => number.to_string(),
        Some(Constant::Null) => "NULL".to_owned(),
        _ => value.sql.clone(),
    }
}
