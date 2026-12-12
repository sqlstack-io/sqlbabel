//! One statement of an effect case as DuckDB SQL, and what it leaves in the catalog: the dispatch, column definitions, and creating and dropping datasets, tables and views.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::alter::alter;
use crate::bigquery::conversion::_helpers::effects::catalog::{
    Catalog, Column, Limit, Name, Relation, relation_name, written,
};
use crate::bigquery::conversion::_helpers::effects::functions::{create_function, drop_function};
use crate::bigquery::conversion::_helpers::effects::rows::rows_statement;
use crate::bigquery::conversion::_helpers::expressions::casts::target_type;
use crate::bigquery::conversion::_helpers::expressions::dispatch::{coerced, expression};
use crate::bigquery::conversion::_helpers::queries::query::query_over;
use crate::bigquery::conversion::_helpers::support::scope::{Columns, Scope, Site, UserFunction};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{
    ALTER_OBJECT_KIND, DDL_RULE, DEFAULT_DATASET, DROP_VIEW_KIND, NUMERIC_COLUMN_SCALE,
    NUMERIC_INTEGER_DIGITS, TRANSACTION_RULE, TRUNCATE_KIND,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// The DuckDB SQL of one statement, the catalog changed as it changes BigQuery's.
pub(crate) fn effect_statement(
    node: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    let rows = matches!(kind, "insert" | "update" | "delete" | "merge");
    if catalog.began.is_some() && !rows && !matches!(kind, "commit" | "rollback") {
        return Err(refused(
            kind,
            format!("no rule converts a {kind} statement inside a transaction"),
        ));
    }
    if rows || kind == TRUNCATE_KIND {
        reads_known(node, catalog)?;
        return rows_statement(kind, payload, catalog, log);
    }
    match kind {
        "transaction" | "commit" | "rollback" => {
            let _rule = log.rule(TRANSACTION_RULE);
            transaction(kind, payload, (catalog, log))
        }
        _ => {
            let _rule = log.rule(DDL_RULE);
            if kind != ALTER_OBJECT_KIND {
                reads_known(node, catalog)?;
            }
            match kind {
                "create_table" => create_table(payload, (catalog, log)),
                "create_view" => create_view(payload, (catalog, log)),
                "create_schema" => create_schema(payload, (catalog, log)),
                "create_object" => create_function(payload, (catalog, log)),
                "drop_table" | "drop_view" => drop_relation(kind, payload, (catalog, log)),
                "drop_function" => drop_function(kind, payload, (catalog, log)),
                "drop_object"
                    if payload.get("kind").and_then(Value::as_str) == Some("TABLE FUNCTION") =>
                {
                    drop_function(kind, payload, (catalog, log))
                }
                "drop_object" => drop_schema(payload, (catalog, log)),
                "alter_object" => alter(payload, (catalog, log)),
                _ => Err(refused(
                    kind,
                    format!("no rule converts a {kind} statement"),
                )),
            }
        }
    }
}

/// `BEGIN [TRANSACTION]`, `COMMIT [TRANSACTION]` and `ROLLBACK [TRANSACTION]`; ROLLBACK restores the catalog BEGIN saw.
fn transaction(
    kind: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    understood(payload, kind, &["transaction_keyword"])?;
    match (kind, catalog.began.take()) {
        ("transaction", None) => {
            catalog.began = Some(Box::new(catalog.clone()));
            Ok("BEGIN TRANSACTION".to_owned())
        }
        ("commit", Some(_)) => Ok("COMMIT".to_owned()),
        ("rollback", Some(before)) => {
            *catalog = *before;
            Ok("ROLLBACK".to_owned())
        }
        _ => Err(outside(
            kind,
            "BigQuery raises on BEGIN inside a transaction, and on COMMIT or ROLLBACK outside one"
                .to_owned(),
        )),
    }
}

/// `CREATE [OR REPLACE] TABLE [IF NOT EXISTS] name`: of columns, `AS` a query, `LIKE`, `COPY` or `CLONE` another table.
fn create_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let table = understood(
        payload,
        "create_table",
        &[
            "name",
            "columns",
            "constraints",
            "if_not_exists",
            "or_replace",
            "as_select",
            "clone_source",
            "is_copy",
            "properties",
        ],
    )?;
    let name = relation_name(field(table, "name"), catalog)?;
    let (or_replace, if_not_exists) = (flag(table, "or_replace"), flag(table, "if_not_exists"));
    let head = format!(
        "CREATE {}TABLE {}{}",
        ["", "OR REPLACE "][usize::from(or_replace)],
        ["", "IF NOT EXISTS "][usize::from(if_not_exists)],
        written(&name)
    );
    let exists = catalog.find(&name)?.is_some();
    match (exists, or_replace, if_not_exists) {
        (_, true, true) => {
            return Err(outside(
                "create_table",
                "BigQuery rejects OR REPLACE with IF NOT EXISTS".to_owned(),
            ));
        }
        (true, false, false) => {
            return Err(outside(
                "create_table",
                format!("`{}` exists, which BigQuery rejects", name.1),
            ));
        }
        (true, false, true)
            if field(table, "as_select").is_null() && !list(table, "columns").is_empty() =>
        {
            let columns = list(table, "columns")
                .iter()
                .map(|node| column(node, log))
                .collect::<Result<Vec<Column>, Refusal>>()?;
            let definitions: Vec<String> = columns.iter().map(definition).collect();
            return Ok(format!("{head} ({})", definitions.join(", ")));
        }
        (true, false, true) => {
            return Err(refused(
                "create_table",
                "no rule converts CREATE TABLE IF NOT EXISTS without columns over an existing table".to_owned(),
            ));
        }
        (true, true, false) => {
            catalog.table(&name)?;
            catalog.unread(&name, "replacing")?;
        }
        _ => {}
    }
    let like = list(table, "properties");
    let (sql, columns) = match (
        field(table, "as_select"),
        field(table, "clone_source"),
        like,
    ) {
        (Value::Null, Value::Null, []) => {
            let columns = list(table, "columns")
                .iter()
                .map(|node| column(node, log))
                .collect::<Result<Vec<Column>, Refusal>>()?;
            let keys = keys(list(table, "constraints"), &columns, catalog)?;
            let definitions: Vec<String> = columns.iter().map(definition).collect();
            let mut relation = Relation::new(name.clone(), false, columns);
            (relation.primary_key, relation.foreign_keys) = keys;
            catalog.remove(&name);
            catalog.relations.push(relation);
            return Ok(format!("{head} ({})", definitions.join(", ")));
        }
        (query, Value::Null, []) if list(table, "columns").is_empty() => {
            let (sql, columns) =
                query_over(query, (&catalog.readable(), &catalog.functions, &[]), log)?;
            stored_types(&columns)?;
            (format!("{head} AS {sql}"), columns)
        }
        (Value::Null, source, []) if list(table, "columns").is_empty() => {
            let source = catalog.table(&relation_name(source, catalog)?)?.clone();
            copied(&source)?;
            (
                format!(
                    "{head} AS FROM {}",
                    written(&(source.dataset.clone(), source.name.clone()))
                ),
                plain(&source.columns),
            )
        }
        (Value::Null, Value::Null, [property]) if list(table, "columns").is_empty() => {
            let like = understood(property, "property", &["like_property"])?;
            let like = understood(field(like, "like_property"), "like_property", &["this"])?;
            let source = match node_kind(field(like, "this")) {
                Some(("table", source)) => catalog.table(&relation_name(source, catalog)?)?.clone(),
                _ => return Err(refused("like_property", "LIKE names no table".to_owned())),
            };
            let definitions: Vec<String> = source.columns.iter().map(definition).collect();
            catalog.remove(&name);
            catalog
                .relations
                .push(Relation::new(name, false, source.columns));
            return Ok(format!("{head} ({})", definitions.join(", ")));
        }
        _ => {
            return Err(refused(
                "create_table",
                "no rule converts columns with a query, or more than one table property".to_owned(),
            ));
        }
    };
    let columns: Vec<Column> = columns
        .into_iter()
        .map(|(name, data_type)| Column {
            name,
            data_type,
            required: false,
            default: None,
            limit: None,
        })
        .collect();
    catalog.remove(&name);
    catalog.relations.push(Relation::new(name, false, columns));
    Ok(sql)
}

/// Refuses copying a table whose columns are `NOT NULL` or have defaults, which `CREATE TABLE AS` does not keep on DuckDB.
fn copied(source: &Relation) -> Result<(), Refusal> {
    match source
        .columns
        .iter()
        .any(|column| column.required || column.default.is_some() || column.limit.is_some())
    {
        true => Err(refused(
            "create_table",
            "no rule copies a table with NOT NULL, default or parameterized columns".to_owned(),
        )),
        false => Ok(()),
    }
}

/// The columns' names and types.
pub(crate) fn plain(columns: &[Column]) -> Columns {
    columns
        .iter()
        .map(|column| (column.name.clone(), column.data_type))
        .collect()
}

/// Refuses a query's columns where one has a type no rule stores in a table.
fn stored_types(columns: &Columns) -> Result<(), Refusal> {
    for (name, data_type) in columns {
        let array = data_type.name().starts_with("ARRAY<") && *data_type != BigqueryType::ArrayJson;
        if !storable(*data_type) && !array {
            return Err(refused(
                "create_table",
                format!("no rule stores the {} column `{name}`", data_type.name()),
            ));
        }
    }
    Ok(())
}

/// Whether a column of `data_type` stores on DuckDB what BigQuery stores: a scalar type other than JSON, INTERVAL and RANGE.
pub(crate) fn storable(data_type: BigqueryType) -> bool {
    use BigqueryType::{
        Bool, Bytes, Date, Datetime, Float64, Int64, Numeric, String, Time, Timestamp,
    };
    matches!(
        data_type,
        Bool | Int64 | Float64 | Numeric | String | Bytes | Date | Datetime | Time | Timestamp
    )
}

/// A column definition: its name, a type `storable` holds, `NOT NULL`, and a default known when converting.
pub(crate) fn column(node: &Value, log: &ProvenanceLog) -> Result<Column, Refusal> {
    let def = understood(
        node,
        "column_def",
        &[
            "name",
            "data_type",
            "nullable",
            "default",
            "constraint_order",
        ],
    )?;
    let name = identifier(field(def, "name"))?;
    let (node, limit) = limited(field(def, "data_type"))?;
    let data_type = target_type(&node)?;
    if !storable(data_type) {
        return Err(refused(
            "column_def",
            format!("no rule stores a {} column", data_type.name()),
        ));
    }
    let default = match (field(def, "default"), limit) {
        (Value::Null, _) => None,
        (_, Some(_)) => {
            return Err(refused(
                "column_def",
                "no rule converts a default of a parameterized column".to_owned(),
            ));
        }
        (node, None) => Some(default_value(node, data_type, log)?),
    };
    Ok(Column {
        name,
        data_type,
        required: field(def, "nullable") == &Value::Bool(false),
        default,
        limit,
    })
}

/// A column's type node without its parameters, and the limit they set: a length of STRING or BYTES, or a precision and scale of NUMERIC within BigQuery's bounds. Parameters of any other type are left on the node, whose conversion refuses them.
fn limited(node: &Value) -> Result<(Value, Option<Limit>), Refusal> {
    let mut node = node.clone();
    let wrapped = node.get("data_type").is_some_and(Value::is_object);
    let payload = match wrapped {
        true => node.get_mut("data_type").and_then(Value::as_object_mut),
        false => node.as_object_mut(),
    };
    let Some(payload) = payload else {
        return Ok((node, None));
    };
    let number = |payload: &serde_json::Map<String, Value>, key: &str| {
        payload.get(key).and_then(Value::as_u64)
    };
    let limit = match payload.get("data_type").and_then(Value::as_str) {
        Some("string" | "var_binary") => match number(payload, "length") {
            Some(0) => {
                return Err(outside(
                    "column_def",
                    "BigQuery rejects a length of 0".to_owned(),
                ));
            }
            length => length.map(Limit::Length),
        },
        Some("decimal") => match (number(payload, "precision"), number(payload, "scale")) {
            (None, None) => None,
            (Some(precision), scale) => {
                let scale = scale.unwrap_or(0);
                if scale > NUMERIC_COLUMN_SCALE
                    || precision <= scale
                    || precision - scale > NUMERIC_INTEGER_DIGITS
                {
                    return Err(outside(
                        "column_def",
                        format!("BigQuery rejects NUMERIC({precision}, {scale})"),
                    ));
                }
                Some(Limit::Digits { precision, scale })
            }
            (None, Some(_)) => {
                return Err(refused(
                    "column_def",
                    "a scale without a precision".to_owned(),
                ));
            }
        },
        _ => return Ok((node, None)),
    };
    for key in ["length", "precision", "scale"] {
        payload.remove(key);
    }
    Ok((node, limit))
}

/// A column's default: a value known when converting, of a type BigQuery assigns to the column.
pub(crate) fn default_value(
    node: &Value,
    data_type: BigqueryType,
    log: &ProvenanceLog,
) -> Result<Emitted, Refusal> {
    let value = constant(node, &[], log)?;
    match value.constant {
        Some(_) => assigned(&value, data_type, "default"),
        None => Err(refused(
            "default",
            "no rule converts a default that is no value known when converting".to_owned(),
        )),
    }
}

/// `node` read with no columns in scope, calling only `functions` of those the case made.
pub(crate) fn constant(
    node: &Value,
    functions: &[UserFunction],
    log: &ProvenanceLog,
) -> Result<Emitted, Refusal> {
    let scope = Scope {
        functions: functions.to_vec(),
        ..Scope::default()
    };
    expression(
        node,
        Site {
            log,
            scope: &scope,
            outputs: false,
        },
    )
}

/// `value` as a column of `target` stores it: the same type, NULL, or an INT64 widened to NUMERIC or FLOAT64; BigQuery rejects the rest.
pub(crate) fn assigned(
    value: &Emitted,
    target: BigqueryType,
    what: &str,
) -> Result<Emitted, Refusal> {
    use BigqueryType::{Float64, Int64, Null, Numeric};
    if !storable(target) {
        return Err(refused(
            what,
            format!(
                "no rule writes a value to a {} column, where BigQuery stores a NULL array as an empty one",
                target.name()
            ),
        ));
    }
    match (value.data_type, target) {
        (from, to) if from == to => Ok(value.clone()),
        (Null, _) | (Int64, Numeric | Float64) => Ok(coerced(value, target)),
        (from, to) => Err(outside(
            what,
            format!(
                "BigQuery does not assign {} to a {} column",
                from.name(),
                to.name()
            ),
        )),
    }
}

/// A column as DuckDB defines it.
pub(crate) fn definition(column: &Column) -> String {
    let name = quoted(&column.name);
    let mut sql = format!("{name} {}", column.data_type.duckdb_name());
    if column.required {
        sql.push_str(" NOT NULL");
    }
    match column.limit {
        Some(Limit::Length(length)) => {
            let measure =
                ["length", "octet_length"][usize::from(column.data_type == BigqueryType::Bytes)];
            sql.push_str(&format!(" CHECK ({measure}({name}) <= {length})"));
        }
        Some(Limit::Digits { precision, scale }) if precision - scale < NUMERIC_INTEGER_DIGITS => {
            sql.push_str(&format!(
                " CHECK (abs({name}) < 1{})",
                "0".repeat((precision - scale) as usize)
            ));
        }
        Some(Limit::Digits { .. }) | None => {}
    }
    if let Some(default) = &column.default {
        sql.push_str(&format!(" DEFAULT {}", default.sql));
    }
    sql
}

/// The primary key's columns and the foreign keys' names of `constraints`, each `NOT ENFORCED` as BigQuery requires; DuckDB is given none, as BigQuery enforces none.
fn keys(
    constraints: &[Value],
    columns: &[Column],
    catalog: &Catalog,
) -> Result<(Option<Vec<String>>, Vec<String>), Refusal> {
    let mut primary = None;
    let mut foreign: Vec<String> = Vec::new();
    for constraint in constraints {
        match node_kind(constraint) {
            Some(("PrimaryKey", key)) if primary.is_none() => {
                primary = Some(key_columns(key, "PrimaryKey", columns)?);
            }
            Some(("ForeignKey", key)) => {
                let key = understood(
                    key,
                    "ForeignKey",
                    &["name", "columns", "references", "modifiers"],
                )?;
                unenforced(field(key, "modifiers"))?;
                let references = understood(
                    field(key, "references"),
                    "references",
                    &["table", "columns"],
                )?;
                catalog.table(&relation_name(field(references, "table"), catalog)?)?;
                match field(key, "name") {
                    Value::Null => {}
                    name => foreign.push(identifier(name)?),
                }
            }
            _ => {
                return Err(refused(
                    "constraint",
                    "no rule converts this table constraint".to_owned(),
                ));
            }
        }
    }
    Ok((primary, foreign))
}

/// The columns of a `NOT ENFORCED` primary key, each a column of the table.
pub(crate) fn key_columns(
    key: &Value,
    kind: &str,
    columns: &[Column],
) -> Result<Vec<String>, Refusal> {
    let key = understood(
        key,
        kind,
        &["name", "columns", "modifiers", "include_columns"],
    )?;
    unenforced(field(key, "modifiers"))?;
    key_columns_of(list(key, "columns"), columns)
}

/// The columns a key names, each an identifier, bare or as an `identifier` node, naming a column of the table.
pub(crate) fn key_columns_of(nodes: &[Value], columns: &[Column]) -> Result<Vec<String>, Refusal> {
    nodes.iter().map(|node| key_column(node, columns)).collect()
}

/// The column one key node names, an identifier, bare or as an `identifier` node, naming a column of the table.
fn key_column(node: &Value, columns: &[Column]) -> Result<String, Refusal> {
    let name = match node_kind(node) {
        Some(("identifier", payload)) => identifier(payload)?,
        _ => identifier(node)?,
    };
    match columns
        .iter()
        .any(|column| column.name.eq_ignore_ascii_case(&name))
    {
        true => Ok(name),
        false => Err(outside(
            "constraint",
            format!("`{name}` is no column of the table"),
        )),
    }
}

/// Refuses a key without `NOT ENFORCED`, which BigQuery rejects.
fn unenforced(modifiers: &Value) -> Result<(), Refusal> {
    match modifiers.get("enforced") {
        Some(Value::Bool(false)) => Ok(()),
        _ => Err(outside(
            "constraint",
            "BigQuery takes only NOT ENFORCED keys".to_owned(),
        )),
    }
}

/// `CREATE [OR REPLACE] VIEW [IF NOT EXISTS] name AS query`, remembering the relations the query reads.
fn create_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let view = understood(
        payload,
        "create_view",
        &[
            "name",
            "query",
            "or_replace",
            "if_not_exists",
            "security_sql_style",
        ],
    )?;
    let name = relation_name(field(view, "name"), catalog)?;
    let (or_replace, if_not_exists) = (flag(view, "or_replace"), flag(view, "if_not_exists"));
    match (
        catalog.find(&name)?.map(|relation| relation.view),
        or_replace,
        if_not_exists,
    ) {
        (_, true, true) => {
            return Err(outside(
                "create_view",
                "BigQuery rejects OR REPLACE with IF NOT EXISTS".to_owned(),
            ));
        }
        (Some(false), _, _) | (Some(true), false, false) => {
            return Err(outside(
                "create_view",
                format!("`{}` exists, which BigQuery rejects", name.1),
            ));
        }
        (Some(true), false, true) => {
            return Ok(format!(
                "CREATE VIEW IF NOT EXISTS {} AS SELECT 1",
                written(&name)
            ));
        }
        (Some(true), true, false) => catalog.unread(&name, "replacing")?,
        (None, _, _) => {}
    }
    let query = field(view, "query");
    let (sql, columns) = query_over(query, (&catalog.readable(), &catalog.functions, &[]), log)?;
    let mut relation = Relation::new(name.clone(), true, Vec::new());
    relation.unreadable = names_unqualified(query);
    relation.columns = columns
        .into_iter()
        .map(|(name, data_type)| Column {
            name,
            data_type,
            required: false,
            default: None,
            limit: None,
        })
        .collect();
    relation.reads = names_read(query, catalog)?;
    catalog.remove(&name);
    catalog.relations.push(relation);
    Ok(format!(
        "CREATE {}VIEW {} AS {sql}",
        ["", "OR REPLACE "][usize::from(or_replace)],
        written(&name)
    ))
}

/// `CREATE SCHEMA [IF NOT EXISTS] dataset`.
fn create_schema(
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let schema = understood(payload, "create_schema", &["name", "if_not_exists"])?;
    let [dataset] = list(schema, "name") else {
        return Err(refused(
            "create_schema",
            "no rule creates a dataset named with its project".to_owned(),
        ));
    };
    let dataset = identifier(dataset)?;
    let if_not_exists = flag(schema, "if_not_exists");
    match (catalog.has_dataset(&dataset), if_not_exists) {
        (true, false) => Err(outside(
            "create_schema",
            format!("`{dataset}` exists, which BigQuery rejects"),
        )),
        (true, true) => Ok(format!("CREATE SCHEMA IF NOT EXISTS {}", quoted(&dataset))),
        (false, _) => {
            catalog.datasets.push(dataset.clone());
            Ok(format!(
                "CREATE SCHEMA {}{}",
                ["", "IF NOT EXISTS "][usize::from(if_not_exists)],
                quoted(&dataset)
            ))
        }
    }
}

/// `DROP SCHEMA [IF EXISTS] dataset [CASCADE | RESTRICT]` of a dataset the case made; RESTRICT, the default, only of an empty one.
fn drop_schema(
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(
        payload,
        "drop_object",
        &["kind", "name", "if_exists", "cascade", "restrict"],
    )?;
    if field(drop, "kind").as_str() != Some("SCHEMA") {
        return Err(refused(
            "drop_object",
            "no rule converts this DROP statement".to_owned(),
        ));
    }
    let name = understood(field(drop, "name"), "table", &["name"])?;
    let dataset = identifier(field(name, "name"))?;
    let cascade = flag(drop, "cascade");
    if dataset == DEFAULT_DATASET {
        return Err(refused(
            "drop_object",
            "no rule drops the recorder's default dataset".to_owned(),
        ));
    }
    if !catalog.has_dataset(&dataset) {
        return match flag(drop, "if_exists") {
            true => Ok(format!("DROP SCHEMA IF EXISTS {}", quoted(&dataset))),
            false => Err(outside(
                "drop_object",
                format!("`{dataset}` is no dataset, which BigQuery rejects"),
            )),
        };
    }
    let held: Vec<Name> = catalog
        .relations
        .iter()
        .filter(|relation| relation.dataset == dataset)
        .map(|relation| (relation.dataset.clone(), relation.name.clone()))
        .collect();
    if catalog
        .functions
        .iter()
        .any(|function| function.dataset.as_deref() == Some(dataset.as_str()))
    {
        return Err(refused(
            "drop_object",
            format!("no rule drops `{dataset}`, which holds functions"),
        ));
    }
    if !held.is_empty() && !cascade {
        return Err(outside(
            "drop_object",
            format!(
                "`{dataset}` holds tables, which BigQuery's DROP SCHEMA without CASCADE rejects"
            ),
        ));
    }
    for name in &held {
        catalog.unread(name, "dropping")?;
        catalog.remove(name);
    }
    catalog.datasets.retain(|made| *made != dataset);
    Ok(format!(
        "DROP SCHEMA {}{}",
        quoted(&dataset),
        ["", " CASCADE"][usize::from(cascade)]
    ))
}

/// `DROP TABLE [IF EXISTS] name` or `DROP VIEW [IF EXISTS] name`, of a relation of that kind.
fn drop_relation(
    kind: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let view = kind == DROP_VIEW_KIND;
    let (name, if_exists) = match view {
        true => {
            let drop = understood(payload, kind, &["name", "if_exists"])?;
            (field(drop, "name"), flag(drop, "if_exists"))
        }
        false => {
            let drop = understood(payload, kind, &["names", "if_exists"])?;
            let [name] = list(drop, "names") else {
                return Err(refused(kind, "no rule drops several tables".to_owned()));
            };
            (name, flag(drop, "if_exists"))
        }
    };
    let name = relation_name(name, catalog)?;
    let sql = format!(
        "DROP {} {}{}",
        ["TABLE", "VIEW"][usize::from(view)],
        ["", "IF EXISTS "][usize::from(if_exists)],
        written(&name)
    );
    match (
        catalog.find(&name)?.map(|relation| relation.view),
        if_exists,
    ) {
        (Some(found), _) if found == view => {
            catalog.unread(&name, "dropping")?;
            catalog.remove(&name);
            Ok(sql)
        }
        (None, true) => Ok(sql),
        _ => Err(outside(
            kind,
            format!(
                "`{}` is no {} of the case, which BigQuery rejects",
                name.1,
                ["table", "view"][usize::from(view)]
            ),
        )),
    }
}

/// Refuses a statement reading a table the case did not make, or naming one with other case than it was made with: BigQuery compares table names with case and DuckDB without. A common table the statement names is read by its name in any case.
fn reads_known(node: &Value, catalog: &Catalog) -> Result<(), Refusal> {
    names_read(node, catalog).map(|_| ())
}

/// The relations `node` reads or writes, each one the case made; common tables are left out.
pub(crate) fn names_read(node: &Value, catalog: &Catalog) -> Result<Vec<Name>, Refusal> {
    let (common, tables): (Vec<String>, Vec<&Value>) = collect(node);
    let mut names: Vec<Name> = Vec::new();
    for table in tables {
        let name = identifier(field_of(table, "name"))?;
        let dataset = match field_of(table, "schema") {
            Value::Null => DEFAULT_DATASET.to_owned(),
            dataset => identifier(dataset)?,
        };
        if dataset == DEFAULT_DATASET
            && field_of(table, "schema").is_null()
            && common.iter().any(|cte| cte.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        if !field_of(table, "catalog").is_null() {
            return Err(refused(
                "table",
                "no rule reads a table named with its project".to_owned(),
            ));
        }
        let name = (dataset, name);
        if catalog.find(&name)?.is_none() {
            return Err(outside(
                "table",
                format!("`{}` is no table the case made", name.1),
            ));
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Whether `node` names a table without its dataset, other than a common table it names: BigQuery makes a view or persistent function whose query does, then rejects every read or call of it.
pub(crate) fn names_unqualified(node: &Value) -> bool {
    let (common, tables): (Vec<String>, Vec<&Value>) = collect(node);
    tables.iter().any(|table| unqualified(table, &common))
}

/// Whether a table node names no dataset and no common table of `common`.
fn unqualified(table: &Value, common: &[String]) -> bool {
    field_of(table, "schema").is_null()
        && field_of(table, "name")
            .get("name")
            .and_then(Value::as_str)
            .is_none_or(|name| !common.iter().any(|cte| cte.eq_ignore_ascii_case(name)))
}

/// The names of common tables and the table nodes under `node`: a `table` whose `name` is an identifier node, unlike a column's qualifier.
fn collect(node: &Value) -> (Vec<String>, Vec<&Value>) {
    let mut common: Vec<String> = Vec::new();
    let mut tables: Vec<&Value> = Vec::new();
    match node {
        Value::Object(object) => {
            for (key, value) in object {
                match (key.as_str(), value) {
                    ("table", Value::Object(table))
                        if table.get("name").is_some_and(Value::is_object) =>
                    {
                        tables.push(value);
                    }
                    ("ctes", Value::Array(ctes)) => {
                        for cte in ctes {
                            if let Some(Value::Object(alias)) = cte.get("alias")
                                && let Some(Value::String(alias)) = alias.get("name")
                            {
                                common.push(alias.clone());
                            }
                        }
                    }
                    _ => {}
                }
                let (inner_common, inner_tables): (Vec<String>, Vec<&Value>) = collect(value);
                common.extend(inner_common);
                tables.extend(inner_tables);
            }
        }
        Value::Array(values) => {
            for value in values {
                let (inner_common, inner_tables): (Vec<String>, Vec<&Value>) = collect(value);
                common.extend(inner_common);
                tables.extend(inner_tables);
            }
        }
        _ => {}
    }
    (common, tables)
}

fn field_of<'a>(node: &'a Value, name: &str) -> &'a Value {
    node.get(name).unwrap_or(&Value::Null)
}
