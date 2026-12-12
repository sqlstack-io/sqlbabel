//! `ALTER TABLE` and `ALTER VIEW` of a relation the case made: one action each, as DuckDB SQL, the catalog changed as BigQuery's changes.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::catalog::{
    Catalog, Name, Relation, relation_name, written,
};
use crate::bigquery::conversion::_helpers::effects::rows::{tuple, word};
use crate::bigquery::conversion::_helpers::effects::statements::{
    column, constant, default_value, key_columns_of,
};
use crate::bigquery::conversion::_helpers::expressions::casts::target_type;
use crate::bigquery::conversion::_helpers::expressions::dispatch::rendered;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{
    ADD_COLUMN_ACTION, ADD_CONSTRAINT_ACTION, COMMENT_RULE, DESCRIPTION_OPTION, DROP_COLUMN_ACTION,
    DROP_CONSTRAINT_ACTION, DROP_PRIMARY_KEY_ACTION, INERT_STATEMENT, RENAME_COLUMN_ACTION,
};
use crate::bigquery::conversion::models::BigqueryType;

/// The DuckDB SQL of `ALTER TABLE name action` or `ALTER VIEW name SET OPTIONS (...)`.
pub(crate) fn alter(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(payload, "alter_object", &["kind", "name", "operands"])?;
    let name = relation_name(field(alter, "name"), catalog)?;
    let view = match field(alter, "kind").as_str() {
        Some("TABLE") => false,
        Some("VIEW") => true,
        _ => {
            return Err(refused(
                "alter_object",
                "no rule alters anything but a table or a view".to_owned(),
            ));
        }
    };
    let [operand] = field(alter, "operands")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    else {
        return Err(refused(
            "alter_object",
            "no rule converts an ALTER of other than one action".to_owned(),
        ));
    };
    let parts = tuple(operand).unwrap_or_default();
    let Some((verb, rest)) = parts.split_first() else {
        return Err(refused("alter_object", "the action is no tuple".to_owned()));
    };
    let verb = word(verb).unwrap_or_default();
    match catalog.find(&name)? {
        Some(relation) if relation.view == view => {}
        Some(_) | None => {
            return Err(outside(
                "alter_object",
                format!(
                    "`{}` is no {} the case made, which BigQuery rejects",
                    name.1,
                    ["table", "view"][usize::from(view)]
                ),
            ));
        }
    }
    if view {
        return match verb {
            "SET OPTIONS" => described((&name, None, true), rest, log),
            _ => Err(refused(
                "alter_object",
                format!("no rule converts ALTER VIEW ... {verb}"),
            )),
        };
    }
    let head = format!("ALTER TABLE {}", written(&name));
    match (verb, rest) {
        ("ADD COLUMN" | "ADD COLUMN IF NOT EXISTS", [definition]) => add_column(
            (&head, &name),
            verb != ADD_COLUMN_ACTION,
            definition,
            (catalog, log),
        ),
        ("DROP COLUMN" | "DROP COLUMN IF EXISTS", [target]) => drop_column(
            (&head, &name),
            verb != DROP_COLUMN_ACTION,
            target,
            (catalog, log),
        ),
        ("RENAME COLUMN" | "RENAME COLUMN IF EXISTS", [from, to]) => rename_column(
            (&head, &name),
            verb != RENAME_COLUMN_ACTION,
            (from, to),
            (catalog, log),
        ),
        ("RENAME TO", [to]) => rename(&head, &name, to, (catalog, log)),
        ("ALTER COLUMN", [target, change]) => {
            alter_column((&head, &name), target, change, (catalog, log))
        }
        ("SET OPTIONS", options) => described((&name, None, false), options, log),
        ("ADD", [key]) => add_primary_key(&name, key, (catalog, log)),
        ("ADD CONSTRAINT" | "ADD CONSTRAINT IF NOT EXISTS", [key_name, key]) => add_foreign_key(
            &name,
            verb != ADD_CONSTRAINT_ACTION,
            (key_name, key),
            (catalog, log),
        ),
        ("DROP PRIMARY KEY" | "DROP PRIMARY KEY IF EXISTS", []) => {
            let table = catalog.table_mut(&name)?;
            match (table.primary_key.take(), verb != DROP_PRIMARY_KEY_ACTION) {
                (None, false) => Err(outside(
                    "alter_object",
                    format!("`{}` has no primary key, which BigQuery rejects", name.1),
                )),
                _ => Ok(INERT_STATEMENT.to_owned()),
            }
        }
        ("DROP CONSTRAINT" | "DROP CONSTRAINT IF EXISTS", [key_name]) => drop_constraint(
            &name,
            verb != DROP_CONSTRAINT_ACTION,
            key_name,
            (catalog, log),
        ),
        _ => Err(refused(
            "alter_object",
            format!("no rule converts ALTER TABLE ... {verb}"),
        )),
    }
}

/// The name a `{"identifier": ...}` node holds.
fn named(node: &Value) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("identifier", payload)) => identifier(payload),
        _ => Err(refused(
            "alter_object",
            "the action names no column".to_owned(),
        )),
    }
}

/// `ADD COLUMN [IF NOT EXISTS] definition`: a nullable column without a default, which BigQuery leaves NULL in each row.
fn add_column(
    (head, name): (&str, &Name),
    if_not_exists: bool,
    definition: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some(("column_def", definition)) = node_kind(definition) else {
        return Err(refused(
            "alter_object",
            "ADD COLUMN defines no column".to_owned(),
        ));
    };
    let added = column(definition, log)?;
    if added.required {
        return Err(outside(
            "alter_object",
            "BigQuery adds no NOT NULL column to a table".to_owned(),
        ));
    }
    if added.default.is_some() {
        return Err(refused(
            "alter_object",
            "no rule adds a column with a default, which DuckDB writes into the rows a table holds"
                .to_owned(),
        ));
    }
    let sql = format!(
        "{head} ADD COLUMN {}{} {}",
        ["", "IF NOT EXISTS "][usize::from(if_not_exists)],
        quoted(&added.name),
        added.data_type.duckdb_name()
    );
    match (
        catalog.table(name)?.column(&added.name).is_some(),
        if_not_exists,
    ) {
        (true, true) => Ok(sql),
        (true, false) => Err(outside(
            "alter_object",
            format!(
                "`{}` has a column `{}`, which BigQuery rejects",
                name.1, added.name
            ),
        )),
        (false, _) => {
            catalog.unread(name, "adding a column")?;
            catalog.table_mut(name)?.columns.push(added);
            Ok(sql)
        }
    }
}

/// `DROP COLUMN [IF EXISTS] column` of a column outside the primary key, the table keeping one at least.
fn drop_column(
    (head, name): (&str, &Name),
    if_exists: bool,
    target: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let target = named(target)?;
    let table = catalog.table(name)?;
    let Some(dropped) = table.column(&target).map(|column| column.name.clone()) else {
        return match if_exists {
            true => Ok(format!("{head} DROP COLUMN IF EXISTS {}", quoted(&target))),
            false => Err(no_column(name, &target)),
        };
    };
    if table.columns.len() == 1 {
        return Err(outside(
            "alter_object",
            format!(
                "`{dropped}` is the only column of `{}`, which BigQuery keeps",
                name.1
            ),
        ));
    }
    in_no_key(table, &dropped, "dropping")?;
    catalog.unread(name, "dropping a column")?;
    catalog
        .table_mut(name)?
        .columns
        .retain(|column| column.name != dropped);
    Ok(format!(
        "{head} DROP COLUMN {}{}",
        ["", "IF EXISTS "][usize::from(if_exists)],
        quoted(&dropped)
    ))
}

/// `RENAME COLUMN [IF EXISTS] from TO to`, to a name no other column has.
fn rename_column(
    (head, name): (&str, &Name),
    if_exists: bool,
    (from, to): (&Value, &Value),
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let (from, to) = (named(from)?, named(to)?);
    let table = catalog.table(name)?;
    let Some(renamed) = table.column(&from).map(|column| column.name.clone()) else {
        return match if_exists {
            true => Ok(INERT_STATEMENT.to_owned()),
            false => Err(no_column(name, &from)),
        };
    };
    if table
        .columns
        .iter()
        .any(|column| column.name != renamed && column.name.eq_ignore_ascii_case(&to))
    {
        return Err(outside(
            "alter_object",
            format!("`{}` has a column `{to}`, which BigQuery rejects", name.1),
        ));
    }
    in_no_key(table, &renamed, "renaming")?;
    catalog.unread(name, "renaming a column")?;
    if let Some(column) = catalog
        .table_mut(name)?
        .columns
        .iter_mut()
        .find(|column| column.name == renamed)
    {
        column.name.clone_from(&to);
    }
    Ok(format!(
        "{head} RENAME COLUMN {} TO {}",
        quoted(&renamed),
        quoted(&to)
    ))
}

/// `RENAME TO name`, in the table's own dataset, to a name no relation there has.
fn rename(
    head: &str,
    name: &Name,
    to: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let to = match node_kind(to) {
        Some(("table", to)) => {
            let to = understood(to, "table", &["name"])?;
            identifier(field(to, "name"))?
        }
        _ => {
            return Err(refused(
                "alter_object",
                "no rule renames a table into another dataset".to_owned(),
            ));
        }
    };
    let target = (name.0.clone(), to.clone());
    if catalog.find(&target)?.is_some() {
        return Err(outside(
            "alter_object",
            format!("`{to}` exists, which BigQuery rejects"),
        ));
    }
    catalog.unread(name, "renaming")?;
    if let Some(relation) = catalog
        .relations
        .iter_mut()
        .find(|relation| relation.dataset == name.0 && relation.name == name.1)
    {
        relation.name.clone_from(&to);
    }
    Ok(format!("{head} RENAME TO {}", quoted(&to)))
}

/// `ALTER COLUMN column` then `SET DATA TYPE`, `SET DEFAULT`, `DROP DEFAULT`, `DROP NOT NULL` or `SET OPTIONS (description = ...)`.
fn alter_column(
    (head, name): (&str, &Name),
    target: &Value,
    change: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let target = named(target)?;
    let Some(current) = catalog.table(name)?.column(&target).cloned() else {
        return Err(no_column(name, &target));
    };
    let parts = tuple(change).unwrap_or_default();
    let (verb, rest) = match (word(change), parts.split_first()) {
        (Some(verb), _) => (verb, &[][..]),
        (None, Some((verb, rest))) => (word(verb).unwrap_or_default(), rest),
        (None, None) => ("", &[][..]),
    };
    let head = format!("{head} ALTER COLUMN {}", quoted(&current.name));
    let changed =
        |catalog: &mut Catalog,
         change: &dyn Fn(&mut crate::bigquery::conversion::_helpers::effects::catalog::Column)|
         -> Result<(), Refusal> {
            if let Some(column) = catalog
                .table_mut(name)?
                .columns
                .iter_mut()
                .find(|column| column.name == current.name)
            {
                change(column);
            }
            Ok(())
        };
    match (verb, rest) {
        ("SET DATA TYPE", [data_type]) => {
            let Some(("data_type", data_type)) = node_kind(data_type) else {
                return Err(refused(
                    "alter_object",
                    "SET DATA TYPE names no type".to_owned(),
                ));
            };
            let to = target_type(data_type)?;
            widened(current.data_type, to)?;
            if current.default.is_some() {
                return Err(refused(
                    "alter_object",
                    "no rule changes the type of a column with a default".to_owned(),
                ));
            }
            catalog.unread(name, "changing a column's type")?;
            changed(catalog, &|column| column.data_type = to)?;
            match current.data_type == to {
                true => Ok(INERT_STATEMENT.to_owned()),
                false => Ok(format!("{head} SET DATA TYPE {}", to.duckdb_name())),
            }
        }
        ("SET DEFAULT", [value]) => {
            let default = default_value(value, current.data_type, log)?;
            let sql = format!("{head} SET DEFAULT {}", default.sql);
            changed(catalog, &|column| column.default = Some(default.clone()))?;
            Ok(sql)
        }
        ("DROP DEFAULT", []) => {
            changed(catalog, &|column| column.default = None)?;
            Ok(format!("{head} DROP DEFAULT"))
        }
        ("DROP NOT NULL", []) => {
            changed(catalog, &|column| column.required = false)?;
            Ok(format!("{head} DROP NOT NULL"))
        }
        ("SET OPTIONS", options) => described((name, Some(&current.name), false), options, log),
        _ => Err(refused(
            "alter_object",
            format!("no rule converts ALTER COLUMN ... {verb}"),
        )),
    }
}

/// Refuses a type change BigQuery's SET DATA TYPE does not make, or one DuckDB makes otherwise: an INT64 widened to NUMERIC or FLOAT64 converts alike on both.
fn widened(from: BigqueryType, to: BigqueryType) -> Result<(), Refusal> {
    use BigqueryType::{Float64, Int64, Numeric};
    match (from, to) {
        (from, to) if from == to => Ok(()),
        (Int64, Numeric | Float64) => Ok(()),
        (Numeric, Float64) => Err(refused(
            "alter_object",
            "no rule widens NUMERIC to FLOAT64, which DuckDB may round otherwise".to_owned(),
        )),
        (from, to) => Err(outside(
            "alter_object",
            format!(
                "BigQuery does not change a {} column to {}",
                from.name(),
                to.name()
            ),
        )),
    }
}

/// `ADD PRIMARY KEY (columns) NOT ENFORCED` of a table without one: BigQuery records the key and DuckDB is given none, as BigQuery enforces none.
fn add_primary_key(
    name: &Name,
    key: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let parts = tuple(key).unwrap_or_default();
    let (Some("PRIMARY KEY"), [columns, enforcement]) = (
        parts.first().and_then(word),
        parts.get(1..).unwrap_or_default(),
    ) else {
        return Err(refused(
            "alter_object",
            "no rule converts this ADD action".to_owned(),
        ));
    };
    unenforced(enforcement)?;
    let table = catalog.table(name)?;
    if table.primary_key.is_some() {
        return Err(outside(
            "alter_object",
            format!("`{}` has a primary key, which BigQuery rejects", name.1),
        ));
    }
    let columns = key_columns_of(tuple(columns).unwrap_or_default(), &table.columns)?;
    catalog.table_mut(name)?.primary_key = Some(columns);
    Ok(INERT_STATEMENT.to_owned())
}

/// `ADD CONSTRAINT [IF NOT EXISTS] name FOREIGN KEY (columns) REFERENCES table (columns) NOT ENFORCED`, recorded as the primary key is.
fn add_foreign_key(
    name: &Name,
    if_not_exists: bool,
    (key_name, key): (&Value, &Value),
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let key_name = named(key_name)?;
    let parts = tuple(key).unwrap_or_default();
    let (Some("FOREIGN KEY"), [columns, references, enforcement]) = (
        parts.first().and_then(word),
        parts.get(1..).unwrap_or_default(),
    ) else {
        return Err(refused(
            "alter_object",
            "no rule converts this ADD CONSTRAINT action".to_owned(),
        ));
    };
    unenforced(enforcement)?;
    let table = catalog.table(name)?;
    key_columns_of(tuple(columns).unwrap_or_default(), &table.columns)?;
    let referenced = tuple(references).unwrap_or_default();
    let (Some("REFERENCES"), [Value::Object(_), ..]) = (
        referenced.first().and_then(word),
        referenced.get(1..).unwrap_or_default(),
    ) else {
        return Err(refused(
            "alter_object",
            "the foreign key references no table".to_owned(),
        ));
    };
    match referenced.get(1).and_then(node_kind) {
        Some(("table", other)) => {
            let other = relation_name(other, catalog)?;
            catalog.table(&other)?;
        }
        _ => {
            return Err(refused(
                "alter_object",
                "the foreign key references no table".to_owned(),
            ));
        }
    }
    let exists = table
        .foreign_keys
        .iter()
        .any(|held| held.eq_ignore_ascii_case(&key_name));
    match (exists, if_not_exists) {
        (true, false) => Err(outside(
            "alter_object",
            format!(
                "`{}` has a constraint `{key_name}`, which BigQuery rejects",
                name.1
            ),
        )),
        (true, true) => Ok(INERT_STATEMENT.to_owned()),
        (false, _) => {
            catalog.table_mut(name)?.foreign_keys.push(key_name);
            Ok(INERT_STATEMENT.to_owned())
        }
    }
}

/// `DROP CONSTRAINT [IF EXISTS] name` of a foreign key the case added.
fn drop_constraint(
    name: &Name,
    if_exists: bool,
    key_name: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let key_name = named(key_name)?;
    let table = catalog.table_mut(name)?;
    let before = table.foreign_keys.len();
    table
        .foreign_keys
        .retain(|held| !held.eq_ignore_ascii_case(&key_name));
    match (
        before == table.foreign_keys.len(),
        if_exists,
        table.primary_key.is_some(),
    ) {
        (false, _, _) | (true, true, false) => Ok(INERT_STATEMENT.to_owned()),
        (true, _, true) => Err(refused(
            "alter_object",
            format!("no rule tells whether `{key_name}` names the primary key"),
        )),
        (true, false, false) => Err(outside(
            "alter_object",
            format!(
                "`{}` has no constraint `{key_name}`, which BigQuery rejects",
                name.1
            ),
        )),
    }
}

/// `SET OPTIONS (description = text)` of a table, view or column, as a DuckDB comment; any other option is refused.
fn described(
    (name, column, view): (&Name, Option<&str>, bool),
    options: &[Value],
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let _rule = log.rule(COMMENT_RULE);
    let [option] = options else {
        return Err(refused(
            "alter_object",
            "no rule sets options other than one description".to_owned(),
        ));
    };
    let Some(("eq", option)) = node_kind(option) else {
        return Err(refused(
            "alter_object",
            "the option is no `name = value`".to_owned(),
        ));
    };
    let option = understood(option, "eq", &["left", "right"])?;
    let key = named(field(option, "left"))?;
    if !key.eq_ignore_ascii_case(DESCRIPTION_OPTION) {
        return Err(refused(
            "alter_object",
            format!("no rule converts the option `{key}`, which DuckDB does not store"),
        ));
    }
    let value = constant(field(option, "right"), &[], log)?;
    if value.constant.is_none()
        || !matches!(value.data_type, BigqueryType::String | BigqueryType::Null)
    {
        return Err(outside(
            "alter_object",
            "BigQuery takes a STRING description known when the statement runs".to_owned(),
        ));
    }
    let target = match column {
        Some(column) => format!("COLUMN {}.{}", written(name), quoted(column)),
        None => format!("{} {}", ["TABLE", "VIEW"][usize::from(view)], written(name)),
    };
    Ok(format!("COMMENT ON {target} IS {}", rendered(&value)))
}

/// Refuses a key without `NOT ENFORCED`, which BigQuery rejects.
fn unenforced(enforcement: &Value) -> Result<(), Refusal> {
    match word(enforcement) {
        Some("NOT ENFORCED") => Ok(()),
        _ => Err(outside(
            "alter_object",
            "BigQuery takes only NOT ENFORCED keys".to_owned(),
        )),
    }
}

/// Refuses changing a column a key names, as BigQuery's checks on that are not modelled.
fn in_no_key(table: &Relation, column: &str, change: &str) -> Result<(), Refusal> {
    let keyed = table
        .primary_key
        .iter()
        .flatten()
        .any(|key| key.eq_ignore_ascii_case(column))
        || !table.foreign_keys.is_empty();
    match keyed {
        true => Err(refused(
            "alter_object",
            format!("no rule converts {change} a column of a table with keys"),
        )),
        false => Ok(()),
    }
}

fn no_column(name: &Name, column: &str) -> Refusal {
    outside(
        "alter_object",
        format!(
            "`{}` has no column `{column}`, which BigQuery rejects",
            name.1
        ),
    )
}
