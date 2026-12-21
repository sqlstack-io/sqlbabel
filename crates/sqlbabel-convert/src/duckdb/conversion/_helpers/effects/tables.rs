//! DDL in an effect case: tables, views and schemas made, altered and dropped in the scratch datasets.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::effects::catalog::{
    Catalog, ColumnOptions, Table, object_name, path, qualified, stored,
};
use crate::duckdb::conversion::_helpers::effects::statements::{Context, stored_value, value};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::queries::query::query;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{DEFAULT_CATALOG, DEFAULT_DATASET};
use crate::duckdb::conversion::models::DuckdbType;

/// Why a constraint refuses: BigQuery enforces none of them. The refusal names `node:constraint`, the constraint itself, which no tree node holds.
const UNENFORCED: &str = "BigQuery enforces no PRIMARY KEY, UNIQUE, CHECK or REFERENCES constraint, where DuckDB rejects the rows they forbid";

/// `CREATE [OR REPLACE] TABLE` with column definitions or `AS` a query. A column's `NOT NULL` and constant `DEFAULT` convert; `USING COMPRESSION` is dropped, as it changes only how DuckDB stores the values.
pub(crate) fn create_table(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(
        payload,
        "create_table",
        &["name", "columns", "constraints", "as_select", "or_replace"],
    )?;
    let name = qualified(field(node, "name"))?;
    reachable(&name.0, catalog)?;
    if !list(node, "constraints").is_empty() {
        return Err(refused("constraint", UNENFORCED.to_owned()));
    }
    let replace = replaced(flag(node, "or_replace"), catalog, (&name.0, &name.1), false)?;
    let target = path((&name.0, &name.1));
    let (sql, columns, options) = match field(node, "as_select") {
        Value::Null => {
            let mut columns = Columns::new();
            let mut options: Vec<ColumnOptions> = Vec::new();
            let mut parts: Vec<String> = Vec::new();
            for column in list(node, "columns") {
                let (part, defined, defined_options) = column_definition(column, context)?;
                parts.push(part);
                columns.push(defined);
                options.push(defined_options);
            }
            (
                format!("CREATE {replace}TABLE {target} ({})", parts.join(", ")),
                columns,
                options,
            )
        }
        select => {
            let (sql, columns) = query(select, context.0, context.1, Some(&catalog.scope(false)))?;
            let columns = columns
                .into_iter()
                .map(|(column, data_type)| Ok((column, stored(data_type)?)))
                .collect::<Result<Columns, Refusal>>()?;
            let options = vec![ColumnOptions::default(); columns.len()];
            (
                format!("CREATE {replace}TABLE {target} AS {sql}"),
                columns,
                options,
            )
        }
    };
    let kept = changed(catalog, (&name.0, &name.1));
    let table = Table {
        dataset: name.0,
        name: name.1,
        columns,
        view: false,
        options,
        rows: field(node, "as_select").is_null().then(Vec::new),
    };
    Ok((sql, kept.with(table)))
}

/// `CREATE [OR REPLACE] [SECURE] VIEW` with an optional column list. `SECURE` is dropped: it hides the view's definition, not its rows.
pub(crate) fn create_view(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(
        payload,
        "create_view",
        &[
            "name",
            "query",
            "columns",
            "or_replace",
            "secure",
            "security_sql_style",
        ],
    )?;
    let name = qualified(field(node, "name"))?;
    reachable(&name.0, catalog)?;
    let replace = replaced(flag(node, "or_replace"), catalog, (&name.0, &name.1), true)?;
    let (sql, mut columns) = query(
        field(node, "query"),
        context.0,
        context.1,
        Some(&catalog.scope(false)),
    )?;
    let names = list(node, "columns")
        .iter()
        .map(|column| object_name(field(understood(column, "column", &["name"])?, "name")))
        .collect::<Result<Vec<String>, Refusal>>()?;
    let renamed = match (names.len(), columns.len()) {
        (0, _) => String::new(),
        (named, all) if named == all => {
            for (column, name) in columns.iter_mut().zip(&names) {
                column.0.clone_from(name);
            }
            let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
            format!(" ({})", quoted_names.join(", "))
        }
        _ => {
            return Err(refused(
                "create_view",
                "the column list names only some of the view's columns, which BigQuery rejects"
                    .to_owned(),
            ));
        }
    };
    let target = path((&name.0, &name.1));
    let kept = changed(catalog, (&name.0, &name.1));
    let options = vec![ColumnOptions::default(); columns.len()];
    let view = Table {
        dataset: name.0,
        name: name.1,
        columns,
        view: true,
        options,
        rows: None,
    };
    Ok((
        format!("CREATE {replace}VIEW {target}{renamed} AS {sql}"),
        kept.with(view),
    ))
}

/// `CREATE SCHEMA [IF NOT EXISTS]`, as a BigQuery dataset in the location the case runs in.
pub(crate) fn create_schema(
    payload: &Value,
    catalog: &Catalog,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, "create_schema", &["name", "if_not_exists"])?;
    let name = match list(node, "name") {
        [schema] => object_name(schema)?,
        [owner, schema] if object_name(owner)? == DEFAULT_CATALOG => object_name(schema)?,
        _ => {
            return Err(refused(
                "create_schema",
                "the schema is in a catalog other than the case's own database".to_owned(),
            ));
        }
    };
    let made = name == DEFAULT_DATASET || catalog.datasets.contains(&name);
    let if_not_exists = flag(node, "if_not_exists");
    if made && !if_not_exists {
        return Err(refused(
            "create_schema",
            format!("the case already has a schema `{name}`"),
        ));
    }
    let mut next = catalog.clone();
    if !made {
        next.datasets.push(name.clone());
    }
    let guard = match if_not_exists {
        true => "IF NOT EXISTS ",
        false => "",
    };
    Ok((format!("CREATE SCHEMA {guard}{}", quoted(&name)), next))
}

/// `ALTER TABLE [IF EXISTS]` with one action: add, drop or rename a column, rename the table, or set a column's default or widen its type within one BigQuery type.
pub(crate) fn alter_table(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, "alter_table", &["name", "actions", "if_exists"])?;
    let name = qualified(field(node, "name"))?;
    let table = catalog.table((&name.0, &name.1))?;
    let [action] = list(node, "actions") else {
        return Err(refused(
            "alter_table",
            "no rule converts several ALTER TABLE actions in one statement".to_owned(),
        ));
    };
    let guard = match flag(node, "if_exists") {
        true => "IF EXISTS ",
        false => "",
    };
    let head = format!("ALTER TABLE {guard}{}", path((&name.0, &name.1)));
    let (clause, altered, whole) = altered(action, table, catalog, context)?;
    let sql = match whole {
        true => clause,
        false => format!("{head} {clause}"),
    };
    Ok((sql, altered.without_views()))
}

/// One `ALTER TABLE` action as BigQuery's clause, with the catalog after it and whether the clause is instead a whole statement.
fn altered(
    action: &Value,
    table: &Table,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog, bool), Refusal> {
    let mut next = table.clone();
    let clause = match node_kind(action) {
        Some(("AddColumn", payload)) => {
            let column = field(understood(payload, "add_column", &["column"])?, "column");
            if column
                .get("constraints")
                .and_then(Value::as_array)
                .is_some_and(|constraints| !constraints.is_empty())
            {
                return Err(refused("constraint", UNENFORCED.to_owned()));
            }
            let (definition, defined, options) = column_definition(column, context)?;
            if let Some(default) = &options.default {
                if next.options.iter().any(|options| options.not_null) {
                    return Err(refused(
                        "add_column",
                        "no rule remakes a table with a NOT NULL column, which adding a column with a default needs".to_owned(),
                    ));
                }
                let filled = format!(
                    "CAST({default} AS {}) AS {}",
                    defined.1.bigquery_name(),
                    quoted(&defined.0)
                );
                next.columns.push(defined);
                next.options.push(options);
                return Ok((rebuilt(&next, &filled), catalog.with(next), true));
            }
            next.columns.push(defined);
            next.options.push(options);
            format!("ADD COLUMN {definition}")
        }
        Some(("DropColumn", payload)) => {
            let column = object_name(field(
                understood(payload, "drop_column", &["name"])?,
                "name",
            ))?;
            let index = position(table, &column)?;
            next.columns.remove(index);
            next.options.remove(index);
            if next.columns.is_empty() {
                return Err(refused(
                    "drop_column",
                    "the table would keep no column".to_owned(),
                ));
            }
            format!("DROP COLUMN {}", quoted(&column))
        }
        Some(("RenameTable", payload)) => {
            let renamed = object_name(field(
                understood(payload, "rename_table", &["name"])?,
                "name",
            ))?;
            if catalog.find((&table.dataset, &renamed)).is_some() {
                return Err(refused(
                    "rename_table",
                    format!("the case already has a table or view `{renamed}`"),
                ));
            }
            next.name.clone_from(&renamed);
            let moved = catalog.without((&table.dataset, &table.name));
            return Ok((
                format!("RENAME TO {}", quoted(&renamed)),
                moved.with(next),
                false,
            ));
        }
        Some(("RenameColumn", payload)) => {
            let payload = understood(payload, "rename_column", &["old_name", "new_name"])?;
            let old = object_name(field(payload, "old_name"))?;
            let new = object_name(field(payload, "new_name"))?;
            let index = position(table, &old)?;
            if table.columns.iter().any(|(column, _)| *column == new) {
                return Err(refused(
                    "rename_column",
                    format!("the table already has a column `{new}`"),
                ));
            }
            next.columns[index].0.clone_from(&new);
            format!("RENAME COLUMN {} TO {}", quoted(&old), quoted(&new))
        }
        Some(("AlterColumn", payload)) => {
            let payload = understood(payload, "alter_column", &["name", "action"])?;
            let column = object_name(field(payload, "name"))?;
            let index = position(table, &column)?;
            let (clause, data_type, default) = column_change(
                field(payload, "action"),
                table.columns[index].clone(),
                context,
            )?;
            next.columns[index].1 = data_type;
            if default.is_some() {
                next.options[index].default = default;
            }
            format!("ALTER COLUMN {} {clause}", quoted(&column))
        }
        Some(("AddConstraint", _)) => return Err(refused("constraint", UNENFORCED.to_owned())),
        Some((kind, _)) => {
            return Err(refused(
                "alter_table",
                format!("no rule converts the ALTER TABLE action {kind}"),
            ));
        }
        None => {
            return Err(refused(
                "alter_table",
                "the action is no single node".to_owned(),
            ));
        }
    };
    Ok((clause, catalog.with(next), false))
}

/// `ADD COLUMN` with a default, which DuckDB fills every existing row with and BigQuery adds no column with: `table` made again with every column's definition, from its rows and `filled`, the new column's value.
fn rebuilt(table: &Table, filled: &str) -> String {
    let definitions: Vec<String> = table
        .columns
        .iter()
        .zip(&table.options)
        .map(|((name, data_type), options)| {
            format!(
                "{} {}{}",
                quoted(name),
                data_type.bigquery_name(),
                options.suffix()
            )
        })
        .collect();
    let kept: Vec<String> = table.columns[..table.columns.len() - 1]
        .iter()
        .map(|(name, _)| quoted(name))
        .collect();
    let target = path((&table.dataset, &table.name));
    format!(
        "CREATE OR REPLACE TABLE {target} ({}) AS SELECT {}, {filled} FROM {target}",
        definitions.join(", "),
        kept.join(", ")
    )
}

/// `SET DEFAULT` to a constant the column holds, or `SET DATA TYPE` to a wider type BigQuery holds alike, with the column's type after it and the default it set.
fn column_change(
    action: &Value,
    (name, data_type): (String, DuckdbType),
    context: Context<'_>,
) -> Result<(String, DuckdbType, Option<String>), Refusal> {
    match node_kind(action) {
        Some(("SetDefault", default)) => {
            let default = constant_default(default, (&name, data_type), context)?;
            Ok((format!("SET DEFAULT {default}"), data_type, Some(default)))
        }
        Some(("SetDataType", payload)) => {
            let wider = stored(target_type(field(
                understood(payload, "set_data_type", &["data_type"])?,
                "data_type",
            ))?)?;
            let widens = match (data_type, wider) {
                (DuckdbType::Signed { bits }, DuckdbType::Signed { bits: to }) => bits <= to,
                (from, to) => from == to,
            };
            match widens {
                true => Ok((
                    format!("SET DATA TYPE {}", wider.bigquery_name()),
                    wider,
                    None,
                )),
                false => Err(outside(
                    "alter_column",
                    format!(
                        "no rule changes a {} column to {}, which DuckDB casts every value for",
                        data_type.name(),
                        wider.name()
                    ),
                )),
            }
        }
        _ => Err(refused(
            "alter_column",
            "no rule converts this ALTER COLUMN action".to_owned(),
        )),
    }
}

/// `DROP TABLE` or `DROP VIEW`, `IF EXISTS` naming one the case may not have made.
pub(crate) fn drop_object(
    kind: &str,
    payload: &Value,
    catalog: &Catalog,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, kind, &["names", "name", "if_exists"])?;
    let (named, view, word) = match kind {
        "drop_view" => (field(node, "name"), true, "VIEW"),
        _ => match list(node, "names") {
            [named] => (named, false, "TABLE"),
            _ => {
                return Err(refused(
                    kind,
                    "no rule drops several tables in one statement".to_owned(),
                ));
            }
        },
    };
    let name = qualified(named)?;
    reachable(&name.0, catalog)?;
    let if_exists = flag(node, "if_exists");
    match (catalog.find((&name.0, &name.1)), if_exists) {
        (Some(found), _) if found.view != view => {
            return Err(refused(
                kind,
                format!(
                    "{} is no {}",
                    path((&name.0, &name.1)),
                    word.to_ascii_lowercase()
                ),
            ));
        }
        (None, false) => {
            return Err(refused(
                kind,
                format!(
                    "no statement before this one made {}",
                    path((&name.0, &name.1))
                ),
            ));
        }
        _ => {}
    }
    let guard = match if_exists {
        true => "IF EXISTS ",
        false => "",
    };
    Ok((
        format!("DROP {word} {guard}{}", path((&name.0, &name.1))),
        catalog.without((&name.0, &name.1)).without_views(),
    ))
}

/// A column definition as BigQuery's, with its name and type.
fn column_definition(
    column: &Value,
    context: Context<'_>,
) -> Result<(String, (String, DuckdbType), ColumnOptions), Refusal> {
    let column = understood(
        column,
        "column",
        &[
            "name",
            "data_type",
            "constraints",
            "default",
            "primary_key",
            "encoding",
        ],
    )?;
    let name = object_name(field(column, "name"))?;
    let data_type = stored(target_type(field(column, "data_type"))?)?;
    let mut options = ColumnOptions::default();
    for constraint in list(column, "constraints") {
        match constraint.as_str() {
            Some("NotNull") => options.not_null = true,
            _ => return Err(refused("constraint", UNENFORCED.to_owned())),
        }
    }
    if flag(column, "primary_key") {
        return Err(refused("constraint", UNENFORCED.to_owned()));
    }
    if !field(column, "default").is_null() {
        options.default = Some(constant_default(
            field(column, "default"),
            (&name, data_type),
            context,
        )?);
    }
    let sql = format!(
        "{} {}{}",
        quoted(&name),
        data_type.bigquery_name(),
        options.suffix()
    );
    Ok((sql, (name, data_type), options))
}

/// A column default as BigQuery SQL: a constant the column holds as DuckDB does, so both engines fill the same value.
fn constant_default(
    node: &Value,
    column: (&str, DuckdbType),
    context: Context<'_>,
) -> Result<String, Refusal> {
    let default = value(node, &Scope::default(), context)?;
    if default.constant.is_none() {
        return Err(refused(
            "default",
            "no rule converts a default computed when each row is written".to_owned(),
        ));
    }
    stored_value(&default, column)
}

/// The index of column `name` in `table`.
fn position(table: &Table, name: &str) -> Result<usize, Refusal> {
    table
        .columns
        .iter()
        .position(|(column, _)| column == name)
        .ok_or_else(|| refused("column", format!("`{}` has no column `{name}`", table.name)))
}

/// Whether the dataset is `main` or one the case created.
fn reachable(dataset: &str, catalog: &Catalog) -> Result<(), Refusal> {
    match dataset == DEFAULT_DATASET || catalog.datasets.iter().any(|made| made == dataset) {
        true => Ok(()),
        false => Err(refused(
            "schema",
            format!("no statement before this one made a schema `{dataset}`"),
        )),
    }
}

/// The catalog before an object `name` is made: without its views where an object of that name is replaced, which a view may read.
fn changed(catalog: &Catalog, name: (&str, &str)) -> Catalog {
    match catalog.find(name) {
        Some(_) => catalog.without_views(),
        None => catalog.clone(),
    }
}

/// `OR REPLACE ` where asked, after checking what the name names now: a new name, or the same kind of object under `OR REPLACE`.
fn replaced(
    or_replace: bool,
    catalog: &Catalog,
    name: (&str, &str),
    view: bool,
) -> Result<&'static str, Refusal> {
    match (catalog.find(name), or_replace) {
        (None, false) => Ok(""),
        (None, true) => Ok("OR REPLACE "),
        (Some(found), true) if found.view == view => Ok("OR REPLACE "),
        _ => Err(refused(
            "create",
            format!("the case already has an object {}", path(name)),
        )),
    }
}
