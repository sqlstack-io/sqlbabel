//! `ALTER TABLE` of a table the case defined: its columns, name and properties, as DuckDB alters them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, plain_name, relation_sql, stored, unqualified, value,
};
use crate::databricks::conversion::_helpers::effects::constants::{
    RECOVER_PARTITIONS_PROPERTY, RENAME_PARTITION_PROPERTY, SET_LOCATION_ACTION,
};
use crate::databricks::conversion::_helpers::effects::masks::mask_action;
use crate::databricks::conversion::_helpers::effects::objects::{
    column_definition, column_sql, foreign_key, key_columns,
};
use crate::databricks::conversion::_helpers::effects::properties::{
    Features, own_key, property_text,
};
use crate::databricks::conversion::_helpers::effects::rejected::partition_rejected;
use crate::databricks::conversion::_helpers::effects::statement_forms::constraint_key;
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, quoted, refused, refused_syntax, understood,
};
use crate::databricks::conversion::constants::{
    DDL_RULE, INERT_STATEMENT, LITERAL_KIND, SCRIPT_ONLY_METADATA,
};
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::statement_keys::constants::{
    ADD_COLUMN_KEY, ADD_COLUMNS_KEY, ADD_CONSTRAINT_KEY, ADD_CONSTRAINT_NOVALIDATE_KEY,
    PARTITION_LOCATION_KEY,
};

/// `ALTER TABLE name action, ...`, each action one DuckDB statement, run in order.
pub(crate) fn alter_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(
        payload,
        "alter_table",
        &["name", "actions", "columns_parenthesized", "partition"],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("alter_table")?;
    let mut name = object_name(field(alter, "name"))?;
    catalog.table(&name, "alter_table")?;
    catalog.lasting(&name, "alter_table")?;
    let actions = list(alter, "actions");
    let partition = list(alter, "partition");
    if !partition.is_empty() {
        return partition_location(&name, partition, actions, (catalog, log));
    }
    if let Some(sql) = partition_actions(&name, actions, (&*catalog, log))? {
        return Ok(sql);
    }
    if actions.is_empty() {
        return Err(refused(
            "alter_table",
            "the ALTER TABLE has no action".to_owned(),
        ));
    }
    let mut written: Vec<String> = Vec::new();
    for action in actions {
        let Some((kind, payload)) = action.as_object().and_then(|object| object.iter().next())
        else {
            return Err(refused("alter_table", "the action has no kind".to_owned()));
        };
        let sql = match kind.as_str() {
            "AddColumn" => {
                let form = match flag(alter, "columns_parenthesized") {
                    true => ADD_COLUMNS_KEY,
                    false => ADD_COLUMN_KEY,
                };
                add_column(&name, payload, form, (catalog, log))?
            }
            "DropColumn" => drop_column(&name, payload, (catalog, log))?,
            "RenameColumn" => rename_column(&name, payload, (catalog, log))?,
            "RenameTable" => {
                let (sql, renamed) = rename_table(&name, payload, (catalog, log))?;
                name = renamed;
                sql
            }
            "AlterColumn" => alter_column(&name, payload, (catalog, log))?,
            "SetTableProperties" => set_properties(&name, payload, catalog)?,
            "SetProperty" => mask_action(&name, payload, (catalog, log))?,
            "UnsetTableProperties" => unset_properties(payload)?,
            "AddConstraint" => add_constraint(&name, payload, (catalog, log))?,
            "DropConstraint" => drop_constraint(&name, payload, (catalog, log))?,
            kind => {
                return Err(refused(
                    "alter_table",
                    format!("no rule converts the ALTER TABLE action {kind}"),
                ));
            }
        };
        written.push(sql);
    }
    Ok(written.join("; "))
}

/// `ALTER TABLE t PARTITION (c = value, ...)` naming the table's own partition columns, then `SET LOCATION 'path'` or `RENAME TO PARTITION (c = literal, ...)`: Databricks rejects the first for every Delta table, as each table of an effect case is, and Unity Catalog the second for every table; any other action on a partition is refused.
fn partition_location(
    table: &str,
    partition: &[Value],
    actions: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let unconverted = || {
        refused(
            "alter_table",
            "no rule converts an ALTER TABLE of a partition other than one SET LOCATION or RENAME TO PARTITION"
                .to_owned(),
        )
    };
    let [action] = actions else {
        return Err(unconverted());
    };
    let renamed = match action.pointer("/SetProperty/properties/0") {
        Some(Value::Array(property)) => match property.as_slice() {
            [Value::String(words), to] if words == RENAME_PARTITION_PROPERTY => Some(to),
            _ => return Err(unconverted()),
        },
        _ if action.get(SET_LOCATION_ACTION).is_some() => None,
        _ => return Err(unconverted()),
    };
    let relation = catalog.table(table, "alter_table")?;
    for item in partition {
        let column = match item.as_array().map(Vec::as_slice) {
            Some([column, _]) => identifier(column)?,
            _ => String::new(),
        };
        if !laid_out(relation, &column) {
            return Err(refused_syntax(
                PARTITION_LOCATION_KEY,
                "no rule converts a partition spec naming other than the table's partition columns"
                    .to_owned(),
            ));
        }
    }
    let Some(to) = renamed else {
        return Ok(partition_rejected(
            "SET LOCATION of a partition",
            table,
            log,
        ));
    };
    let spec = to
        .pointer("/partition/expressions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    spec_columns(relation, spec)?;
    Ok(partition_rejected("RENAME of a partition", table, log))
}

/// `ADD [IF NOT EXISTS] PARTITION (c = literal, ...) ...` or `DROP [IF EXISTS] PARTITION (c = literal, ...), ...` of a table the case partitioned, each spec naming its partition columns, or `RECOVER PARTITIONS` of any lasting table the case created: Databricks rejects each for every Delta table, as each table of an effect case is. `None` for an ALTER TABLE of other actions; one mixing both kinds, a partition's LOCATION and PURGE, which no recording shows, are refused.
fn partition_actions(
    table: &str,
    actions: &[Value],
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Option<String>, Refusal> {
    let refuse = |reason: &str| refused("alter_table", reason.to_owned());
    let mut rejected: Option<&str> = None;
    for action in actions {
        let Some((kind, payload)) = action.as_object().and_then(|object| object.iter().next())
        else {
            return Ok(None);
        };
        let recover = payload.pointer("/properties/0/0").and_then(Value::as_str)
            == Some(RECOVER_PARTITIONS_PROPERTY);
        let named = match kind.as_str() {
            "AddPartition" => "ALTER TABLE ADD PARTITION",
            "DropPartition" => "ALTER TABLE DROP PARTITION",
            "SetProperty"
                if recover
                    && payload
                        .get("properties")
                        .and_then(Value::as_array)
                        .is_some_and(|properties| properties.len() == 1) =>
            {
                "ALTER TABLE RECOVER PARTITIONS"
            }
            _ => {
                return match rejected {
                    Some(_) => Err(refuse(
                        "no rule converts an ALTER TABLE mixing partition actions with others",
                    )),
                    None => Ok(None),
                };
            }
        };
        rejected = Some(named);
        let relation = catalog.table(table, "alter_table")?;
        match kind.as_str() {
            "AddPartition" => {
                let added = understood(
                    payload,
                    "alter_table",
                    &["partition", "if_not_exists", "location"],
                )?;
                if !field(added, "location").is_null() {
                    return Err(refuse(
                        "no recording shows how Databricks rejects ADD PARTITION with a LOCATION",
                    ));
                }
                let spec = field(added, "partition")
                    .pointer("/partition/expressions")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                spec_columns(relation, spec)?;
            }
            "DropPartition" => {
                let dropped = understood(
                    payload,
                    "alter_table",
                    &["partitions", "if_exists", "purge"],
                )?;
                if flag(dropped, "purge") {
                    return Err(refuse(
                        "no recording shows how Databricks rejects DROP PARTITION with PURGE",
                    ));
                }
                for spec in list(dropped, "partitions") {
                    let pairs = spec.as_array().map(Vec::as_slice).unwrap_or_default();
                    if pairs.is_empty() {
                        return Err(refuse("the DROP PARTITION names no partition"));
                    }
                    for pair in pairs {
                        let (column, value) = match pair.as_array().map(Vec::as_slice) {
                            Some([column, value]) => (identifier(column)?, value),
                            _ => (String::new(), &Value::Null),
                        };
                        spec_value(relation, &column, value)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(rejected.map(|named| partition_rejected(named, table, log)))
}

/// Refuses a `PARTITION (c = literal, ...)` spec, as `=` comparisons, unless each names a partition column of `relation` with a literal value.
fn spec_columns(relation: &Relation, spec: &[Value]) -> Result<(), Refusal> {
    if spec.is_empty() {
        return Err(refused(
            "alter_table",
            "the partition spec names no column".to_owned(),
        ));
    }
    for item in spec {
        let column = match item.pointer("/eq/left/column/name") {
            Some(name) => identifier(name)?,
            None => String::new(),
        };
        spec_value(
            relation,
            &column,
            item.pointer("/eq/right").unwrap_or(&Value::Null),
        )?;
    }
    Ok(())
}

/// Refuses a spec's `column = value` unless `column` is a partition column of `relation` and `value` a literal, as every recording shows.
fn spec_value(relation: &Relation, column: &str, value: &Value) -> Result<(), Refusal> {
    if !relation.partitioned || !laid_out(relation, column) {
        return Err(refused(
            "alter_table",
            "no rule converts a partition spec naming other than the partition columns of a table the case partitioned"
                .to_owned(),
        ));
    }
    match value.get(LITERAL_KIND) {
        Some(_) => Ok(()),
        None => Err(refused(
            "alter_table",
            "no rule converts a partition spec of other than literal values".to_owned(),
        )),
    }
}

/// Whether `column` is one of the partition or clustering columns of `relation`, compared without case.
fn laid_out(relation: &Relation, column: &str) -> bool {
    relation
        .layout
        .iter()
        .any(|laid| laid.eq_ignore_ascii_case(column))
}

/// `ADD COLUMN c type`, the statement form `form`: Databricks reads every existing row's new column as NULL, so a default or `NOT NULL`, which DuckDB would fill rows with, is refused. Its comment, which DuckDB is not told, relies on script_only_metadata.
fn add_column(
    table: &str,
    payload: &Value,
    form: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let add = understood(payload, "add_column", &["column", "keyword"])?;
    catalog.unviewed("add_column", None)?;
    let column = column_definition(field(add, "column"), false, (catalog, log))?;
    if column.not_null {
        return Err(refused(
            "add_column",
            "no rule adds a NOT NULL column to a table that may hold rows".to_owned(),
        ));
    }
    if table.contains('.') && column.data_type == DatabricksType::String {
        return Err(refused(
            "add_column",
            "no rule shows which collation a STRING column added to a table in a schema the case created takes"
                .to_owned(),
        ));
    }
    let relation = catalog.relation_mut(table)?;
    if relation.has_column(&column.name) {
        return Err(refused(
            "add_column",
            format!(
                "`{}` exists, and Databricks raises an error DuckDB words otherwise",
                column.name
            ),
        ));
    }
    let sql = format!(
        "ALTER TABLE {} ADD COLUMN {}",
        relation_sql(table),
        column_sql(&column)
    );
    if column.comment.is_some() {
        log.divergence(SCRIPT_ONLY_METADATA, &format!("syntax:{form}"));
    }
    relation.columns.push(column);
    Ok(sql)
}

/// Whether `column` is one of the table's primary key columns.
fn keyed(relation: &Relation, column: &str) -> bool {
    relation
        .primary_key
        .as_ref()
        .is_some_and(|(_, columns)| columns.iter().any(|keyed| keyed == column))
}

/// Refuses dropping or renaming a column of a table without column mapping, which Databricks rejects with an error DuckDB has no counterpart of.
fn mapped(catalog: &Catalog, table: &str, kind: &str) -> Result<(), Refusal> {
    catalog.unviewed(kind, None)?;
    match catalog.relation(table)?.column_mapping {
        true => Ok(()),
        false => Err(refused(
            kind,
            "the table names no columns by name in its files, so Databricks rejects the change"
                .to_owned(),
        )),
    }
}

/// `DROP COLUMN [IF EXISTS] c`, on a table with column mapping, leaving at least one column; a missing column with `IF EXISTS` changes nothing.
fn drop_column(
    table: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_column", &["name", "keyword", "if_exists"])?;
    mapped(catalog, table, "drop_column")?;
    let column = identifier(field(drop, "name"))?;
    let relation = catalog.relation_mut(table)?;
    if flag(drop, "if_exists") && !relation.has_column(&column) {
        return Ok(INERT_STATEMENT.to_owned());
    }
    let column = relation.column(&column)?.name.clone();
    unmasked(relation, &column, "drop_column")?;
    if relation.layout.contains(&column) || keyed(relation, &column) {
        return Err(refused(
            "drop_column",
            format!(
                "`{column}` partitions, clusters or keys the table, and Databricks does not drop it"
            ),
        ));
    }
    if relation.columns.len() == 1 {
        return Err(refused(
            "drop_column",
            "no rule drops a table's last column".to_owned(),
        ));
    }
    relation.columns.retain(|existing| existing.name != column);
    Ok(format!(
        "ALTER TABLE {} DROP COLUMN {}",
        relation_sql(table),
        quoted(&column)
    ))
}

/// Refuses `column` of `relation` when a mask covers it, as no recording shows what Databricks does to the mask.
fn unmasked(relation: &Relation, column: &str, kind: &str) -> Result<(), Refusal> {
    match relation.mask(column) {
        Some(_) => Err(refused(
            kind,
            format!(
                "`{column}` is masked, and no recording shows what Databricks does to its mask"
            ),
        )),
        None => Ok(()),
    }
}

/// `RENAME COLUMN c TO d`, on a table with column mapping.
fn rename_column(
    table: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let rename = understood(payload, "rename_column", &["old_name", "new_name"])?;
    mapped(catalog, table, "rename_column")?;
    let old = identifier(field(rename, "old_name"))?;
    let new = plain_name(&identifier(field(rename, "new_name"))?, "rename_column")?;
    let relation = catalog.relation_mut(table)?;
    let old = relation.column(&old)?.name.clone();
    unmasked(relation, &old, "rename_column")?;
    if relation.has_column(&new) {
        return Err(refused(
            "rename_column",
            format!("`{new}` exists, and Databricks raises an error DuckDB words otherwise"),
        ));
    }
    for column in &mut relation.columns {
        if column.name == old {
            column.name.clone_from(&new);
        }
    }
    let keys = relation
        .primary_key
        .iter_mut()
        .flat_map(|(_, columns)| columns);
    for named in relation.layout.iter_mut().chain(keys) {
        if *named == old {
            named.clone_from(&new);
        }
    }
    Ok(format!(
        "ALTER TABLE {} RENAME COLUMN {} TO {}",
        relation_sql(table),
        quoted(&old),
        quoted(&new)
    ))
}

/// `RENAME TO other`, and the table's new name.
fn rename_table(
    table: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<(String, String), Refusal> {
    let rename = understood(payload, "rename_table", &["name"])?;
    unqualified(table, "rename_table")?;
    let target = plain_name(&identifier(field(rename, "name"))?, "rename_table")?;
    catalog.unvolumed(&target, "rename_table")?;
    if catalog.defines(&target) {
        return Err(refused(
            "rename_table",
            format!("`{target}` exists, and Databricks raises an error DuckDB words otherwise"),
        ));
    }
    if !catalog.relation(table)?.masks.is_empty() {
        return Err(refused(
            "rename_table",
            format!(
                "`{table}` has a column mask, and no recording shows whether Databricks keeps it when the table is renamed"
            ),
        ));
    }
    catalog.unviewed("rename_table", None)?;
    catalog.relation_mut(table)?.name.clone_from(&target);
    Ok((
        format!(
            "ALTER TABLE {} RENAME TO {}",
            relation_sql(table),
            quoted(&target)
        ),
        target,
    ))
}

/// `ALTER | CHANGE COLUMN c COMMENT 'text' | SET NOT NULL | DROP NOT NULL | SET DEFAULT value | DROP DEFAULT`.
fn alter_column(
    table: &str,
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let change = understood(
        payload,
        "alter_column",
        &["name", "action", "column_keyword", "keyword"],
    )?;
    let relation = catalog.relation(table)?;
    let column = relation
        .column(&identifier(field(change, "name"))?)?
        .clone();
    let head = format!(
        "ALTER TABLE {} ALTER COLUMN {}",
        relation_sql(table),
        quoted(&column.name)
    );
    let defaults = relation.defaults;
    let action = field(change, "action");
    let (sql, not_null, default) = match (action.as_str(), action.as_object()) {
        (Some("SetNotNull"), _) => (format!("{head} SET NOT NULL"), true, column.default.clone()),
        (Some("DropNotNull"), _) if keyed(relation, &column.name) => {
            return Err(refused(
                "alter_column",
                format!(
                    "`{}` is a primary key column, which Databricks keeps NOT NULL",
                    column.name
                ),
            ));
        }
        (Some("DropNotNull"), _) => (
            format!("{head} DROP NOT NULL"),
            false,
            column.default.clone(),
        ),
        (Some("DropDefault"), _) => (format!("{head} DROP DEFAULT"), column.not_null, None),
        (None, Some(object)) if object.contains_key("Comment") => {
            let text = object["Comment"].as_str().unwrap_or_default();
            if let Some(changed) = catalog
                .relation_mut(table)?
                .columns
                .iter_mut()
                .find(|changed| changed.name == column.name)
            {
                changed.comment = Some(text.to_owned());
            }
            return Ok(format!(
                "COMMENT ON COLUMN {}.{} IS '{}'",
                relation_sql(table),
                quoted(&column.name),
                text.replace('\'', "''")
            ));
        }
        (None, Some(object)) if object.contains_key("SetDefault") => {
            if !defaults {
                return Err(refused(
                    "alter_column",
                    "a column default needs the table's allowColumnDefaults feature, without which Databricks rejects it"
                        .to_owned(),
                ));
            }
            let stored = stored(
                &value(&object["SetDefault"], (catalog, log))?,
                column.data_type,
            )?;
            (
                format!("{head} SET DEFAULT {stored}"),
                column.not_null,
                Some(stored),
            )
        }
        _ => {
            return Err(refused(
                "alter_column",
                "no rule converts this ALTER COLUMN action".to_owned(),
            ));
        }
    };
    let relation = catalog.relation_mut(table)?;
    for existing in &mut relation.columns {
        if existing.name == column.name {
            existing.not_null = not_null;
            existing.default.clone_from(&default);
        }
    }
    Ok(sql)
}

/// `SET TBLPROPERTIES (key = value, ...)`: features the table gains, or keys of the user's own; neither changes what DuckDB stores.
fn set_properties(table: &str, payload: &Value, catalog: &mut Catalog) -> Result<String, Refusal> {
    let set = understood(payload, "set_table_properties", &["properties"])?;
    let mut features = Features::default();
    for pair in list(set, "properties") {
        let [key, value] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused(
                "set_table_properties",
                "no rule reads a table property that is no `key = value`".to_owned(),
            ));
        };
        features.property(&property_text(key)?, &property_text(value)?)?;
    }
    let relation = catalog.relation_mut(table)?;
    relation.defaults |= features.defaults;
    relation.catalog_managed |= features.catalog_managed;
    relation.column_mapping |= features.column_mapping;
    Ok(INERT_STATEMENT.to_owned())
}

/// `UNSET TBLPROPERTIES [IF EXISTS] (key, ...)` of keys of the user's own; unsetting a feature is refused.
fn unset_properties(payload: &Value) -> Result<String, Refusal> {
    let unset = understood(
        payload,
        "unset_table_properties",
        &["properties", "if_exists"],
    )?;
    if field(unset, "if_exists") != &Value::Bool(true) {
        return Err(refused(
            "unset_table_properties",
            "without IF EXISTS Databricks raises an error for a key the table lacks, and no rule tracks the keys"
                .to_owned(),
        ));
    }
    for key in list(unset, "properties") {
        let key = property_text(key)?;
        if !own_key(&key) {
            return Err(refused(
                "unset_table_properties",
                format!("no rule shows what unsetting `{key}` changes"),
            ));
        }
    }
    Ok(INERT_STATEMENT.to_owned())
}

/// `ADD CONSTRAINT name PRIMARY KEY (columns)` or `ADD [CONSTRAINT name] FOREIGN KEY (columns) REFERENCES ...`: informational in Databricks, so DuckDB is not told, relying on script_only_metadata; a table with a primary key is refused a second, as Databricks rejects it.
fn add_constraint(
    table: &str,
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let key = constraint_key(payload, (ADD_CONSTRAINT_KEY, ADD_CONSTRAINT_NOVALIDATE_KEY));
    let script_only = || log.divergence(SCRIPT_ONLY_METADATA, &format!("syntax:{key}"));
    if let Some(body) = payload.get("ForeignKey") {
        let fields = understood(
            body,
            "foreign_key",
            &["columns", "references", "modifiers", "name"],
        )?;
        let local: Vec<String> = list(fields, "columns")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?;
        let columns = catalog.relation(table)?.columns.clone();
        foreign_key(
            (&local, &columns),
            (field(fields, "references"), body.get("modifiers")),
            catalog,
            key,
        )?;
        catalog.foreign_key = Some(key);
        script_only();
        return Ok(INERT_STATEMENT.to_owned());
    }
    let Some(primary) = payload.get("PrimaryKey") else {
        return Err(refused_syntax(
            key,
            "no rule converts a constraint other than an informational PRIMARY KEY or FOREIGN KEY"
                .to_owned(),
        ));
    };
    let relation = catalog.relation_mut(table)?;
    if relation.primary_key.is_some() {
        return Err(refused(
            "add_constraint",
            "the table has a primary key, and Databricks rejects a second".to_owned(),
        ));
    }
    relation.primary_key = Some(key_columns(primary, &relation.columns)?);
    script_only();
    Ok(INERT_STATEMENT.to_owned())
}

/// `DROP CONSTRAINT [IF EXISTS] name` of the table's informational primary key; a name it lacks is refused without `IF EXISTS`, as Databricks rejects it.
fn drop_constraint(
    table: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_constraint", &["name", "if_exists"])?;
    let name = identifier(field(drop, "name"))?;
    let relation = catalog.relation_mut(table)?;
    let held = relation
        .primary_key
        .as_ref()
        .is_some_and(|(key, _)| key.eq_ignore_ascii_case(&name));
    match (held, field(drop, "if_exists") == &Value::Bool(true)) {
        (true, _) => relation.primary_key = None,
        (false, true) => {}
        (false, false) => {
            return Err(refused(
                "drop_constraint",
                format!("`{name}` is no constraint of `{table}`, which Databricks rejects"),
            ));
        }
    }
    Ok(INERT_STATEMENT.to_owned())
}
