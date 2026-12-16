//! The tables and views an effect case creates, alters, comments on and drops, as DuckDB defines them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Column, PrimaryKey, Relation, object_name, plain_name, relation_sql, stored,
    unqualified, value,
};
use crate::databricks::conversion::_helpers::effects::properties::{Features, properties};
use crate::databricks::conversion::_helpers::effects::rejected::{hive_table, temporary_view};
use crate::databricks::conversion::_helpers::effects::statement_forms::{
    constraint_key, create_table_keys,
};
use crate::databricks::conversion::_helpers::effects::statements::zone_recorded;
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, quoted, refused, refused_syntax,
    string_literal, understood,
};
use crate::databricks::conversion::_helpers::support::typing::databricks_type;
use crate::databricks::conversion::constants::{
    CREATE_VIEW_CONSTRUCT, DDL_RULE, INERT_STATEMENT, NULL_KIND, SCRIPT_ONLY_METADATA,
    TABLE_COMMENT_KIND, TEMPORARY_CATALOG,
};
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::statement_keys::constants::{
    COLUMN_CONSTRAINT_KEY, CREATE_TABLE_KEY, DROP_TEMPORARY_TABLE_KEY, TABLE_CONSTRAINT_KEY,
    TABLE_CONSTRAINT_NOVALIDATE_KEY,
};

/// `CREATE [OR REPLACE] TABLE [IF NOT EXISTS] name (columns) | LIKE source | AS query`, with only properties that change nothing DuckDB stores.
pub(crate) fn create_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_table",
        &[
            "name",
            "columns",
            "constraints",
            "properties",
            "or_replace",
            "if_not_exists",
            "as_select",
            "clone_source",
            "shallow_clone",
            "deep_clone",
            "temporary",
        ],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("create_table")?;
    let name = catalog.resolved(&object_name(field(create, "name"))?);
    if let Some(sql) = hive_table(create, &name, (catalog, log))? {
        return Ok(sql);
    }
    catalog
        .rejected_tables
        .retain(|rejected| !rejected.eq_ignore_ascii_case(&name));
    catalog.unvolumed(&name, "create_table")?;
    let temporary = flag(create, "temporary");
    if temporary {
        temporary_table(create, &name, catalog)?;
    }
    let lower_case = schema_collation(&name, catalog)?;
    let (replace, if_not_exists) = (flag(create, "or_replace"), flag(create, "if_not_exists"));
    let shallow = flag(create, "shallow_clone");
    let mut constraints: Vec<&Value> = list(create, "constraints").iter().collect();
    let like = constraints
        .iter()
        .position(|constraint| constraint.get("Like").is_some())
        .map(|at| constraints.remove(at));
    let features = properties(list(create, "properties"))?;
    if replace && features.catalog_managed {
        return Err(refused(
            "create_table",
            "Databricks turns catalog commits on only in a plain CREATE TABLE".to_owned(),
        ));
    }
    if existing_relation(&name, (replace, if_not_exists), catalog)? {
        return Ok(INERT_STATEMENT.to_owned());
    }
    let head = format!(
        "CREATE {}{}TABLE {}{}",
        if replace { "OR REPLACE " } else { "" },
        if temporary { "TEMPORARY " } else { "" },
        if if_not_exists { "IF NOT EXISTS " } else { "" },
        relation_sql(&name)
    );
    let mut primary_key: Option<PrimaryKey> = None;
    let defined = list(create, "columns").is_empty() && constraints.is_empty();
    let (sql, columns) = match (like, field(create, "as_select")) {
        _ if lower_case && !list(create, "columns").is_empty() => {
            let (mut columns, keyed, referencing) =
                defined_columns(create, &features, (catalog, log))?;
            if keyed.is_some() || referencing {
                return Err(refused_syntax(
                    COLUMN_CONSTRAINT_KEY,
                    "no rule converts a column's own constraint in a schema that compares by lower case"
                        .to_owned(),
                ));
            }
            primary_key = primary_keys(&constraints, &columns)?;
            for column in &mut columns {
                if column.data_type == DatabricksType::String {
                    column.data_type = DatabricksType::LowerCaseString;
                }
            }
            if like.is_some() || !field(create, "as_select").is_null() {
                return Err(refused(
                    "create_table",
                    "no rule converts a table defined by both columns and a query or source"
                        .to_owned(),
                ));
            }
            (format!("{head} ({})", column_list(&columns)), columns)
        }
        _ if lower_case => {
            return Err(refused(
                "create_table",
                "no rule shows which collation a table copied or selected into a UTF8_LCASE schema gives its columns"
                    .to_owned(),
            ));
        }
        (None, Value::Null) if defined && !field(create, "clone_source").is_null() => {
            let source = object_name(field(create, "clone_source"))?;
            catalog.lasting(&source, "create_table")?;
            let source = catalog.table(&source, "create_table")?;
            if shallow && source.shallow_clone {
                return Err(refused(
                    "create_table",
                    format!(
                        "`{}` is a shallow clone, which Unity Catalog does not clone shallowly",
                        source.name
                    ),
                ));
            }
            if source
                .columns
                .iter()
                .any(|column| column.not_null || column.default.is_some())
                || !source.layout.is_empty()
                || source.primary_key.is_some()
                || source.defaults
                || source.catalog_managed
                || source.column_mapping
                || !source.masks.is_empty()
            {
                return Err(refused(
                    "create_table",
                    "no rule shows which of the source's constraints, defaults, features, masks and layout CLONE copies"
                        .to_owned(),
                ));
            }
            let columns = source.columns.clone();
            (
                format!("{head} AS SELECT * FROM {}", relation_sql(&source.name)),
                columns,
            )
        }
        _ if !field(create, "clone_source").is_null() => {
            return Err(refused(
                "create_table",
                "no rule converts a CLONE that also defines columns or a query".to_owned(),
            ));
        }
        (Some(like), Value::Null) if list(create, "columns").is_empty() => {
            let source = object_name(like.pointer("/Like/source").unwrap_or(&Value::Null))?;
            catalog.lasting(&source, "create_table")?;
            let source = catalog.table(&source, "create_table")?;
            if source
                .columns
                .iter()
                .any(|column| column.not_null || column.default.is_some())
                || !source.layout.is_empty()
                || !source.masks.is_empty()
            {
                return Err(refused(
                    "create_table",
                    "no rule shows which of the source's constraints, defaults, masks and layout LIKE copies"
                        .to_owned(),
                ));
            }
            let columns = source.columns.clone();
            (format!("{head} ({})", column_list(&columns)), columns)
        }
        (None, Value::Null) => {
            let (columns, key) = keyed_columns(create, &constraints, &features, (catalog, log))?;
            primary_key = key;
            (format!("{head} ({})", column_list(&columns)), columns)
        }
        (None, query) if list(create, "columns").is_empty() && constraints.is_empty() => {
            let (sql, read) = defined_query(query, log, &catalog.readable())?;
            let columns: Vec<Column> = read
                .into_iter()
                .map(|(name, data_type)| Column {
                    name,
                    data_type,
                    not_null: false,
                    default: None,
                    default_zoned: true,
                    comment: None,
                })
                .collect();
            (format!("{head} AS {sql}"), columns)
        }
        _ => {
            return Err(refused(
                "create_table",
                "no rule converts a table defined by both columns and a query or source".to_owned(),
            ));
        }
    };
    let layout = features.layout(&columns)?;
    for column in &columns {
        plain_name(&column.name, "column")?;
    }
    catalog.relations.retain(|relation| relation.name != name);
    catalog.relations.push(Relation {
        name,
        columns,
        view: false,
        defaults: features.defaults,
        catalog_managed: features.catalog_managed,
        column_mapping: features.column_mapping,
        primary_key,
        partitioned: !features.partitioned.is_empty(),
        layout,
        shallow_clone: shallow,
        temporary,
        ..Relation::default()
    });
    catalog.temporary_tables |= temporary;
    script_only_metadata(payload, log);
    Ok(sql)
}

/// Records script_only_metadata at each form of the converted `CREATE TABLE` `payload` that keeps metadata DuckDB is not told: a column's comment, and each informational key on a column or the table.
fn script_only_metadata(payload: &Value, log: &ProvenanceLog) {
    let commented = list_of(payload, "columns")
        .iter()
        .any(|column| !field_of(column, "comment").is_null());
    let keys = create_table_keys(payload).into_iter().filter(|key| {
        [
            COLUMN_CONSTRAINT_KEY,
            TABLE_CONSTRAINT_KEY,
            TABLE_CONSTRAINT_NOVALIDATE_KEY,
        ]
        .contains(key)
    });
    for form in commented
        .then_some(CREATE_TABLE_KEY)
        .into_iter()
        .chain(keys)
    {
        log.divergence(SCRIPT_ONLY_METADATA, &format!("syntax:{form}"));
    }
}

/// The columns of a `CREATE TABLE` that lists its own, with its primary key, written on a column or as a table constraint; each informational foreign key, on a column or the table, must name the primary key of a table the case created.
fn keyed_columns(
    create: &serde_json::Map<String, Value>,
    constraints: &[&Value],
    features: &Features,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<(Vec<Column>, Option<PrimaryKey>), Refusal> {
    let (columns, keyed, referencing) = defined_columns(create, features, (catalog, log))?;
    if referencing {
        catalog.foreign_key = Some(COLUMN_CONSTRAINT_KEY);
    }
    let (foreign, constraints): (Vec<&Value>, Vec<&Value>) = constraints
        .iter()
        .partition(|constraint| constraint.get("ForeignKey").is_some());
    for constraint in foreign {
        let key = constraint_key(
            constraint,
            (TABLE_CONSTRAINT_KEY, TABLE_CONSTRAINT_NOVALIDATE_KEY),
        );
        let body = &constraint["ForeignKey"];
        let local: Vec<String> = list_of(body, "columns")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?;
        if !field_of(body, "on_delete").is_null() || !field_of(body, "on_update").is_null() {
            return Err(refused_syntax(
                key,
                "no rule converts a foreign key with a referential action, which Databricks rejects".to_owned(),
            ));
        }
        foreign_key(
            (&local, &columns),
            (field_of(body, "references"), body.get("modifiers")),
            catalog,
            key,
        )?;
        catalog.foreign_key = Some(key);
    }
    let primary_key = match (primary_keys(&constraints, &columns)?, keyed) {
        (None, keyed) => keyed,
        (key, None) => key,
        (Some(_), Some(_)) => {
            return Err(refused(
                "create_table",
                "a table has one primary key, and Databricks rejects a second".to_owned(),
            ));
        }
    };
    Ok((columns, primary_key))
}

/// Refuses a `CREATE TEMPORARY TABLE` outside the shape recorded: a new unqualified name, its own columns, no properties, no OR REPLACE or IF NOT EXISTS, and no rows returned for it.
fn temporary_table(create: &Payload, name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    let recorded = !name.contains('.')
        && !catalog.defines(name)
        && !catalog.returning
        && !flag(create, "or_replace")
        && !flag(create, "if_not_exists")
        && !list(create, "columns").is_empty()
        && list(create, "constraints").is_empty()
        && list(create, "properties").is_empty()
        && field(create, "as_select").is_null()
        && field(create, "clone_source").is_null();
    match recorded {
        true => Ok(()),
        false => Err(refused(
            "create_table",
            "no recording shows Databricks creating a temporary table other than by a new name and its own columns"
                .to_owned(),
        )),
    }
}

/// `DROP {TEMPORARY | TEMP} TABLE [IF EXISTS] name` of a temporary table the case created, read from a utility statement's operands, as DuckDB's DROP of the table in its `temp` catalog.
pub(crate) fn drop_temporary_table(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("utility_statement")?;
    let (if_exists, table) = match operands {
        [table] => (false, table),
        [option, table]
            if option
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
                == Some("IF EXISTS") =>
        {
            (true, table)
        }
        _ => {
            return Err(refused_syntax(
                DROP_TEMPORARY_TABLE_KEY,
                "no rule converts DROP TEMPORARY TABLE of other than one table".to_owned(),
            ));
        }
    };
    let name = object_name(table)?;
    let dropped = format!(
        "DROP TABLE {}{}.{}",
        if if_exists { "IF EXISTS " } else { "" },
        TEMPORARY_CATALOG,
        quoted(&name)
    );
    match catalog.relation(&name) {
        Ok(relation) if relation.temporary => {
            catalog.unviewed("drop_table", None)?;
            catalog
                .relations
                .retain(|relation| !relation.name.eq_ignore_ascii_case(&name));
            Ok(dropped)
        }
        Err(_) if if_exists && !name.contains('.') => Ok(dropped),
        _ => Err(refused_syntax(
            DROP_TEMPORARY_TABLE_KEY,
            format!(
                "`{name}` is no temporary table the case created, so Databricks raises an error DuckDB words otherwise"
            ),
        )),
    }
}

/// Whether a `CREATE TABLE` of `name` does nothing because the table exists and IF NOT EXISTS is given; an existing relation that Databricks would not replace, or would reject, is refused.
fn existing_relation(
    name: &str,
    (replace, if_not_exists): (bool, bool),
    catalog: &Catalog,
) -> Result<bool, Refusal> {
    match catalog.relation(name) {
        Ok(existing) if existing.view => Err(refused(
            "create_table",
            format!("`{name}` names a view, which Databricks does not replace with a table"),
        )),
        Ok(_) if if_not_exists => Ok(true),
        Ok(existing) if replace && existing.shallow_clone => Err(refused(
            "create_table",
            format!("`{name}` is a shallow clone, which Unity Catalog does not replace"),
        )),
        Ok(existing) if replace && !existing.masks.is_empty() => Err(refused(
            "create_table",
            format!(
                "`{name}` has a column mask, and no recording shows whether Databricks keeps it when the table is replaced"
            ),
        )),
        Ok(_) if replace => catalog.unviewed("create_table", None).map(|()| false),
        Ok(_) => Err(refused(
            "create_table",
            format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
        )),
        Err(_) => Ok(false),
    }
}

/// Whether the table `name` is created in a schema whose default collation is UTF8_LCASE; a schema the case did not create is refused, as no rule knows its collation.
fn schema_collation(name: &str, catalog: &Catalog) -> Result<bool, Refusal> {
    let Some((schema, _)) = name.rsplit_once('.') else {
        return Ok(false);
    };
    match catalog.schema(schema) {
        Some(schema) => Ok(schema.lower_case),
        None => Err(refused(
            "create_table",
            format!(
                "this script doesn't create the schema `{schema}`, so no rule knows its default collation"
            ),
        )),
    }
}

/// The columns a `CREATE TABLE` lists, each default stored as its column's type; a default needs the table's column defaults feature, as Databricks requires.
fn defined_columns(
    create: &serde_json::Map<String, Value>,
    features: &Features,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(Vec<Column>, Option<PrimaryKey>, bool), Refusal> {
    let mut columns: Vec<Column> = Vec::new();
    let mut references: Vec<(String, Value, Option<Value>)> = Vec::new();
    let mut keyed: Option<PrimaryKey> = None;
    for node in list(create, "columns") {
        let mut node = node.clone();
        let own = column_constraints(&mut node)?;
        let column = column_definition(&node, features.defaults, (catalog, log))?;
        for constraint in own {
            match constraint {
                ColumnConstraint::PrimaryKey(name) if column.not_null && keyed.is_none() => {
                    keyed = Some((name, vec![column.name.clone()]));
                }
                ColumnConstraint::PrimaryKey(_) => {
                    return Err(refused_syntax(
                        COLUMN_CONSTRAINT_KEY,
                        format!(
                            "`{}` is no NOT NULL column, or the table has a primary key already, which Databricks rejects",
                            column.name
                        ),
                    ));
                }
                ColumnConstraint::References(target, modifiers) => {
                    references.push((column.name.clone(), target, modifiers));
                }
            }
        }
        columns.push(column);
    }
    if columns.is_empty() {
        return Err(refused(
            "create_table",
            "no rule converts a table without columns".to_owned(),
        ));
    }
    for (column, target, modifiers) in &references {
        foreign_key(
            (std::slice::from_ref(column), &columns),
            (target, modifiers.as_ref()),
            catalog,
            COLUMN_CONSTRAINT_KEY,
        )?;
    }
    Ok((columns, keyed, !references.is_empty()))
}

/// A constraint a column definition writes for itself, which Databricks keeps as information only.
enum ColumnConstraint {
    /// `CONSTRAINT name PRIMARY KEY`, by its name.
    PrimaryKey(String),
    /// `[FOREIGN KEY] REFERENCES table [(column)]`, with its modifiers.
    References(Value, Option<Value>),
}

/// The constraints the column definition `node` writes for itself, taken out of it: an informational PRIMARY KEY or REFERENCES; any other, such as UNIQUE or CHECK, is refused.
fn column_constraints(node: &mut Value) -> Result<Vec<ColumnConstraint>, Refusal> {
    let Some(fields) = node.as_object_mut() else {
        return Ok(Vec::new());
    };
    let refuse = || {
        refused_syntax(
            COLUMN_CONSTRAINT_KEY,
            "no rule converts a column's own constraint other than an informational PRIMARY KEY or REFERENCES"
                .to_owned(),
        )
    };
    let order: Vec<String> = match fields
        .remove("constraint_order")
        .map(serde_json::from_value)
    {
        None => Vec::new(),
        Some(Ok(order)) => order,
        Some(Err(_)) => return Err(refuse()),
    };
    let names = fields.remove("constraint_names").unwrap_or(Value::Null);
    let modifiers = fields.remove("constraint_modifiers").unwrap_or(Value::Null);
    let constraints = fields.remove("constraints").unwrap_or(Value::Null);
    let primary = fields.remove("primary_key") == Some(Value::Bool(true));
    if fields.get("unique").and_then(Value::as_bool) == Some(true) {
        return Err(refuse());
    }
    let at = |listed: &Value, index: usize| {
        listed
            .as_array()
            .and_then(|pairs| {
                pairs
                    .iter()
                    .find(|pair| pair.get(0).and_then(Value::as_u64) == Some(index as u64))
            })
            .and_then(|pair| pair.get(1))
            .cloned()
    };
    let mut written = constraints
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter();
    let mut own: Vec<ColumnConstraint> = Vec::new();
    for (index, kind) in order.iter().enumerate() {
        let modifier = at(&modifiers, index);
        match kind.as_str() {
            "PrimaryKey" if primary => {
                if modifier.is_some() {
                    return Err(refuse());
                }
                let Some(name) = at(&names, index) else {
                    return Err(refused_syntax(
                        COLUMN_CONSTRAINT_KEY,
                        "no rule converts a primary key without a name, which Databricks names itself".to_owned(),
                    ));
                };
                own.push(ColumnConstraint::PrimaryKey(plain_name(
                    &identifier(&name)?,
                    "primary_key",
                )?));
            }
            "References" => match written.next() {
                Some(Value::Object(mut constraint)) if at(&names, index).is_none() => {
                    let Some(target) = constraint.remove("References") else {
                        return Err(refuse());
                    };
                    own.push(ColumnConstraint::References(target, modifier));
                }
                _ => return Err(refuse()),
            },
            _ => return Err(refuse()),
        }
    }
    match written.next().is_none()
        && (!primary
            || own
                .iter()
                .any(|kept| matches!(kept, ColumnConstraint::PrimaryKey(_))))
    {
        true => Ok(own),
        false => Err(refuse()),
    }
}

/// An informational foreign key: the columns `local` of the table being defined, among `columns`, reference the primary key of a table the case defined, its columns in order or none named, each local column of its key column's type. Databricks keeps it as information only, so DuckDB is not told; RELY, which lets Databricks rewrite queries by it, an enforced key or one naming another table's other columns is refused under `key`.
pub(crate) fn foreign_key(
    (local, columns): (&[String], &[Column]),
    (references, modifiers): (&Value, Option<&Value>),
    catalog: &Catalog,
    key: &'static str,
) -> Result<(), Refusal> {
    let refuse = |reason: String| refused_syntax(key, reason);
    if let Some(modifiers) = modifiers {
        let set = |name: &str| {
            modifiers
                .get(name)
                .is_some_and(|value| !value.is_null() && value != &Value::Bool(false))
        };
        if set("rely")
            || set("enforced")
            || set("using")
            || set("deferrable")
            || set("initially_deferred")
            || set("not_valid")
        {
            return Err(refuse(
                "no rule converts a foreign key Databricks relies on or enforces".to_owned(),
            ));
        }
    }
    let references = understood(
        references,
        "references",
        &["columns", "table", "has_foreign_key_keywords"],
    )?;
    let target = catalog.table(&object_name(field(references, "table"))?, "references")?;
    let Some((_, primary)) = &target.primary_key else {
        return Err(refuse(format!(
            "`{}` has no primary key, which a Databricks foreign key references",
            target.name
        )));
    };
    let named: Vec<String> = list(references, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let same = |left: &[String], right: &[String]| {
        left.len() == right.len()
            && left
                .iter()
                .zip(right)
                .all(|(left, right)| left.eq_ignore_ascii_case(right))
    };
    if !(named.is_empty() || same(&named, primary)) || local.len() != primary.len() {
        return Err(refuse(
            "no rule converts a foreign key that does not reference its table's primary key, column for column".to_owned(),
        ));
    }
    for (local, referenced) in local.iter().zip(primary) {
        let typed = |relation: &[Column], name: &str| {
            relation
                .iter()
                .find(|column| column.name.eq_ignore_ascii_case(name))
                .map(|column| column.data_type)
        };
        let (Some(own), Some(theirs)) = (typed(columns, local), typed(&target.columns, referenced))
        else {
            return Err(refuse(format!("`{local}` is no column of the table")));
        };
        if own != theirs {
            return Err(refuse(format!(
                "`{local}` is of another type than the key column `{referenced}` it references"
            )));
        }
    }
    Ok(())
}

/// A list field of a node's payload, none when absent.
fn list_of<'a>(payload: &'a Value, name: &str) -> &'a [Value] {
    payload
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The field `name` of a node's payload, or null.
fn field_of<'a>(payload: &'a Value, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}

/// One column definition: a name, a type, `NOT NULL`, a default where `defaults` allows one and a comment, which only `DESCRIBE TABLE` reads.
pub(crate) fn column_definition(
    node: &Value,
    defaults: bool,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Column, Refusal> {
    let constrained = node
        .get("constraints")
        .and_then(Value::as_array)
        .is_some_and(|constraints| !constraints.is_empty())
        || ["primary_key", "unique"]
            .iter()
            .any(|name| node.get(*name).and_then(Value::as_bool) == Some(true));
    if constrained {
        return Err(refused_syntax(
            COLUMN_CONSTRAINT_KEY,
            "no rule converts a column's own constraint, such as PRIMARY KEY or REFERENCES"
                .to_owned(),
        ));
    }
    let column = understood(
        node,
        "column_def",
        &["name", "data_type", "nullable", "default", "comment"],
    )?;
    let name = plain_name(&identifier(field(column, "name"))?, "column")?;
    let data_type = stored_type(field(column, "data_type"))?;
    let default_zoned = zone_recorded(field(column, "default"), &[], false);
    let default = match field(column, "default") {
        Value::Null => None,
        _ if !defaults => {
            return Err(refused(
                "column_def",
                "a column default needs the table's allowColumnDefaults feature, without which Databricks rejects it"
                    .to_owned(),
            ));
        }
        node => Some(stored(&value(node, (catalog, log))?, data_type)?),
    };
    Ok(Column {
        name,
        data_type,
        not_null: field(column, "nullable") == &Value::Bool(false),
        default,
        default_zoned,
        comment: field(column, "comment").as_str().map(str::to_owned),
    })
}

/// A column's type, one whose values both engines store and probes read alike.
fn stored_type(node: &Value) -> Result<DatabricksType, Refusal> {
    use DatabricksType as T;
    let data_type = databricks_type(node)?;
    match data_type {
        T::Boolean
        | T::TinyInt
        | T::SmallInt
        | T::Int
        | T::BigInt
        | T::Double
        | T::Decimal { .. }
        | T::String
        | T::Date => Ok(data_type),
        other => Err(refused(
            "column_def",
            format!(
                "no rule stores a {} column as Databricks does",
                other.name()
            ),
        )),
    }
}

/// The name and columns of a table's one `CONSTRAINT name PRIMARY KEY (columns)`: Databricks keeps it as information only, never enforced, so DuckDB is not told, relying on script_only_metadata; each key column must exist and be `NOT NULL`, as Databricks requires.
fn primary_keys(constraints: &[&Value], columns: &[Column]) -> Result<Option<PrimaryKey>, Refusal> {
    let mut named: Option<PrimaryKey> = None;
    for constraint in constraints {
        let Some(key) = constraint.get("PrimaryKey") else {
            return Err(refused_syntax(
                constraint_key(
                    constraint,
                    (TABLE_CONSTRAINT_KEY, TABLE_CONSTRAINT_NOVALIDATE_KEY),
                ),
                "no rule converts a constraint other than an informational PRIMARY KEY".to_owned(),
            ));
        };
        if named.is_some() {
            return Err(refused(
                "create_table",
                "a table has one primary key, and Databricks rejects a second".to_owned(),
            ));
        }
        named = Some(key_columns(key, columns)?);
    }
    Ok(named)
}

/// The name and columns of an informational `CONSTRAINT name PRIMARY KEY`, its columns each existing and `NOT NULL`; a key without a name is refused, as Databricks names it.
pub(crate) fn key_columns(
    key: &Value,
    columns: &[Column],
) -> Result<(String, Vec<String>), Refusal> {
    let key = understood(
        key,
        "primary_key",
        &["columns", "name", "has_constraint_keyword", "modifiers"],
    )?;
    if list(key, "columns").is_empty() {
        return Err(refused(
            "primary_key",
            "the primary key names no columns".to_owned(),
        ));
    }
    let mut keyed: Vec<String> = Vec::new();
    for named in list(key, "columns") {
        let named = identifier(named)?;
        let found = columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(&named));
        match found {
            Some(column) if column.not_null => keyed.push(column.name.clone()),
            _ => {
                return Err(refused(
                    "primary_key",
                    format!(
                        "`{named}` is no NOT NULL column, which a Databricks primary key needs"
                    ),
                ));
            }
        }
    }
    match field(key, "name") {
        Value::Null => Err(refused(
            "primary_key",
            "no rule converts a primary key without a name, which Databricks names itself"
                .to_owned(),
        )),
        name => Ok((plain_name(&identifier(name)?, "primary_key")?, keyed)),
    }
}

/// The DuckDB column list of `columns`, with each `NOT NULL` and default.
pub(crate) fn column_list(columns: &[Column]) -> String {
    let written: Vec<String> = columns.iter().map(column_sql).collect();
    written.join(", ")
}

/// One column as DuckDB defines it.
pub(crate) fn column_sql(column: &Column) -> String {
    let mut sql = format!(
        "{} {}",
        quoted(&column.name),
        column.data_type.duckdb_name()
    );
    if column.not_null {
        sql.push_str(" NOT NULL");
    }
    if let Some(default) = &column.default {
        sql.push_str(&format!(" DEFAULT {default}"));
    }
    sql
}

/// `CREATE [OR REPLACE] VIEW [schema.]name [(columns)] AS query`, in the case's schema or one the case created that compares by bytes.
pub(crate) fn create_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_view",
        &[
            "name",
            "columns",
            "query",
            "or_replace",
            "security_sql_style",
        ],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("create_view")?;
    let name = object_name(field(create, "name"))?;
    if let Some((schema, _)) = name.split_once('.') {
        let created = catalog.position.is_none()
            && name.matches('.').count() == 1
            && catalog
                .schema(schema)
                .is_some_and(|schema| !schema.lower_case);
        if !created {
            unqualified(&name, "create_view")?;
        }
    }
    let replace = flag(create, "or_replace");
    catalog.unvolumed(&name, "create_view")?;
    match catalog.relation(&name) {
        Ok(existing) if !existing.view => {
            return Err(refused(
                "create_view",
                format!("`{name}` names a table, which Databricks does not replace with a view"),
            ));
        }
        Ok(_) if replace => {}
        Ok(_) => {
            return Err(refused(
                "create_view",
                format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
            ));
        }
        Err(_) => {}
    }
    let query = field(create, "query");
    if catalog.reads_temporary(query) {
        return temporary_view(query, &name, (catalog, log));
    }
    let (sql, mut columns) = view_query(query, (&name, "create_view"), (catalog, log))?;
    let renamed: Vec<String> = list(create, "columns")
        .iter()
        .map(|column| {
            let column = understood(column, "view_column", &["name", "comment"])?;
            plain_name(&identifier(field(column, "name"))?, "column")
        })
        .collect::<Result<_, _>>()?;
    let names = match renamed.len() {
        0 => String::new(),
        count if count == columns.len() => {
            for (column, name) in columns.iter_mut().zip(&renamed) {
                column.name.clone_from(name);
            }
            let quoted_names: Vec<String> = renamed.iter().map(|name| quoted(name)).collect();
            format!(" ({})", quoted_names.join(", "))
        }
        _ => {
            return Err(refused(
                "create_view",
                "the view names another number of columns than its query returns".to_owned(),
            ));
        }
    };
    if list(create, "columns").iter().any(|column| {
        column
            .get("comment")
            .is_some_and(|comment| !comment.is_null())
    }) {
        log.divergence(SCRIPT_ONLY_METADATA, CREATE_VIEW_CONSTRUCT);
    }
    catalog.relations.retain(|relation| relation.name != name);
    catalog.relations.push(Relation {
        name: name.clone(),
        columns,
        view: true,
        ..Relation::default()
    });
    Ok(format!(
        "CREATE {}VIEW {}{names} AS {sql}",
        if replace { "OR REPLACE " } else { "" },
        relation_sql(&name)
    ))
}

/// A view's query as DuckDB SQL and its columns; a view reading itself is refused.
pub(crate) fn view_query(
    query: &Value,
    (name, kind): (&str, &str),
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(String, Vec<Column>), Refusal> {
    if catalog.reads_temporary(query) {
        return Err(refused(
            kind,
            "a view over a temporary table, which Databricks rejects for a lasting view and DuckDB binds when the view is read"
                .to_owned(),
        ));
    }
    let readable: Vec<_> = catalog
        .readable()
        .into_iter()
        .filter(|(relation, _, _)| !relation.eq_ignore_ascii_case(name))
        .collect();
    let (sql, read) = defined_query(query, log, &readable)?;
    let columns = read
        .into_iter()
        .map(|(name, data_type)| Column {
            name,
            data_type,
            not_null: false,
            default: None,
            default_zoned: true,
            comment: None,
        })
        .collect::<Vec<_>>();
    for column in &columns {
        plain_name(&column.name, "column")?;
    }
    Ok((sql, columns))
}

/// `ALTER VIEW name RENAME TO other | AS query`.
pub(crate) fn alter_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(payload, "alter_view", &["name", "actions"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("alter_view")?;
    let name = object_name(field(alter, "name"))?;
    if !catalog.relation(&name)?.view {
        return Err(refused(
            "alter_view",
            format!("`{name}` is a table, which ALTER VIEW does not change"),
        ));
    }
    let [action] = list(alter, "actions") else {
        return Err(refused(
            "alter_view",
            "no rule converts ALTER VIEW with other than one action".to_owned(),
        ));
    };
    match (action.get("Rename"), action.get("AsSelect")) {
        (Some(rename), None) => {
            let target = plain_name(
                &identifier(field(understood(rename, "rename", &["name"])?, "name"))?,
                "alter_view",
            )?;
            catalog.unvolumed(&target, "alter_view")?;
            if catalog.defines(&target) {
                return Err(refused(
                    "alter_view",
                    format!(
                        "`{target}` exists, and Databricks raises an error DuckDB words otherwise"
                    ),
                ));
            }
            catalog.unviewed("alter_view", Some(&name))?;
            catalog.relation_mut(&name)?.name.clone_from(&target);
            Ok(format!(
                "ALTER VIEW {} RENAME TO {}",
                quoted(&name),
                quoted(&target)
            ))
        }
        (None, Some(query)) => {
            catalog.unviewed("alter_view", Some(&name))?;
            let (sql, columns) = view_query(query, (&name, "create_view"), (catalog, log))?;
            let view = catalog.relation_mut(&name)?;
            view.view_source = None;
            view.columns = columns;
            Ok(format!("CREATE OR REPLACE VIEW {} AS {sql}", quoted(&name)))
        }
        _ => Err(refused(
            "alter_view",
            "no rule converts this ALTER VIEW action".to_owned(),
        )),
    }
}

/// `DROP TABLE [IF EXISTS] name`.
pub(crate) fn drop_table(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_table", &["names", "if_exists"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("drop_table")?;
    let [name] = list(drop, "names") else {
        return Err(refused(
            "drop_table",
            "no rule converts DROP TABLE of other than one table".to_owned(),
        ));
    };
    dropped(
        &object_name(name)?,
        (flag(drop, "if_exists"), false),
        (catalog, log),
    )
}

/// `DROP VIEW [IF EXISTS] name`.
pub(crate) fn drop_view(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_view", &["name", "if_exists"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("drop_view")?;
    dropped(
        &object_name(field(drop, "name"))?,
        (flag(drop, "if_exists"), true),
        (catalog, log),
    )
}

/// Drops table or view `name`, or nothing when it does not exist and `IF EXISTS` says so; a table a view may read is refused.
fn dropped(
    name: &str,
    (if_exists, view): (bool, bool),
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let kind = if view { "VIEW" } else { "TABLE" };
    match catalog.relation(name) {
        Err(_) if if_exists => Ok(format!("DROP {kind} IF EXISTS {}", relation_sql(name))),
        Err(refusal) => Err(refusal),
        Ok(relation) if relation.temporary => Err(refused(
            "drop",
            format!("`{name}` is a temporary table, which no recording shows DROP TABLE dropping"),
        )),
        Ok(relation) if relation.view != view => Err(refused(
            "drop",
            format!(
                "`{name}` is no {}, so Databricks raises an error DuckDB words otherwise",
                kind.to_ascii_lowercase()
            ),
        )),
        Ok(_) => {
            if !view {
                catalog.unviewed("drop_table", None)?;
            }
            catalog
                .relations
                .retain(|relation| !relation.name.eq_ignore_ascii_case(name));
            Ok(format!(
                "DROP {kind} {}{}",
                if if_exists { "IF EXISTS " } else { "" },
                relation_sql(name)
            ))
        }
    }
}

/// `COMMENT ON TABLE name IS 'text' | NULL`, which the tables probe reads.
pub(crate) fn comment(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let comment = understood(payload, "comment", &["this", "kind", "expression"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("comment")?;
    if field(comment, "kind").as_str() != Some(TABLE_COMMENT_KIND) {
        return Err(refused(
            "comment",
            "no rule converts a comment on anything but a table".to_owned(),
        ));
    }
    let name = object_name(field(comment, "this"))?;
    catalog.table(&name, "comment")?;
    catalog.lasting(&name, "comment")?;
    let text = match field(comment, "expression") {
        node if node_kind(node).is_some_and(|(kind, _)| kind == NULL_KIND) => "NULL".to_owned(),
        node => match string_literal(node) {
            Some(text) => format!("'{}'", text.replace('\'', "''")),
            None => {
                return Err(refused(
                    "comment",
                    "no rule converts a comment that is no string literal".to_owned(),
                ));
            }
        },
    };
    Ok(format!(
        "COMMENT ON TABLE {} IS {text}",
        relation_sql(&name)
    ))
}
