//! The schemas an effect case creates and alters, and the collation each gives the STRING columns of tables created in it later.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Schema, object_name, plain_name,
};
use crate::databricks::conversion::_helpers::effects::properties::own_key;
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, quoted, refused, string_literal, understood,
};
use crate::databricks::conversion::constants::{
    BINARY_COLLATION, DDL_RULE, DEFAULT_COLLATION_PROPERTY, EXISTING_SCHEMAS, INERT_STATEMENT,
    LOWER_CASE_COLLATION, SHOWN_SCHEMA_COLUMN,
};

/// `CREATE {SCHEMA | DATABASE} [IF NOT EXISTS] name [DEFAULT COLLATION name] [WITH DBPROPERTIES (...)]`, with properties only of the user's own keys, which nothing reads.
pub(crate) fn create_schema(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_schema",
        &["name", "if_not_exists", "properties", "keyword"],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("create_schema")?;
    let [name] = list(create, "name") else {
        return Err(refused(
            "create_schema",
            "no rule converts a schema of another catalog".to_owned(),
        ));
    };
    let name = plain_name(&identifier(name)?, "create_schema")?;
    if EXISTING_SCHEMAS.contains(&name.as_str()) {
        return Err(refused(
            "create_schema",
            format!("`{name}` exists before the case runs, in Databricks or DuckDB"),
        ));
    }
    let if_not_exists = flag(create, "if_not_exists");
    let sql = format!(
        "CREATE SCHEMA {}{}",
        if if_not_exists { "IF NOT EXISTS " } else { "" },
        quoted(&name)
    );
    if catalog.schema(&name).is_some() {
        return match if_not_exists {
            true => Ok(sql),
            false => Err(refused(
                "create_schema",
                format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
            )),
        };
    }
    let mut lower_case = false;
    for property in list(create, "properties") {
        match node_kind(property) {
            Some(("property", setting)) => lower_case = default_collation(setting)?,
            Some(("properties", listed)) => own_properties(listed)?,
            _ => {
                return Err(refused(
                    "create_schema",
                    "no rule converts this schema option".to_owned(),
                ));
            }
        }
    }
    catalog.schemas.push(Schema { name, lower_case });
    Ok(sql)
}

/// `SHOW {SCHEMAS | DATABASES} LIKE 'name'` of one plain name, which matches that schema alone, compared without case: DuckDB lists the schema of that name in its own catalog under Databricks's column. Another pattern, a scope or no LIKE is refused, as it may list schemas the case did not create.
pub(crate) fn show(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "like", "like_keyword"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("show")?;
    let kind = field(show, "this").as_str().unwrap_or_default();
    let pattern = string_literal(field(show, "like"));
    let name = match (kind, pattern) {
        ("SCHEMAS" | "DATABASES", Some(pattern)) => {
            let name = plain_name(pattern, "show")?;
            let scripted = catalog
                .scripted_schemas
                .iter()
                .any(|scripted| scripted.eq_ignore_ascii_case(&name));
            (scripted && !EXISTING_SCHEMAS.contains(&name.as_str())).then_some(name)
        }
        _ => None,
    };
    let Some(name) = name else {
        return Err(refused(
            "show",
            format!("no rule converts SHOW {kind} but of LIKE one plain name the script creates"),
        ));
    };
    Ok(format!(
        "SELECT schema_name AS \"{SHOWN_SCHEMA_COLUMN}\" FROM information_schema.schemata \
         WHERE catalog_name = current_database() AND lower(schema_name) = '{name}' ORDER BY 1"
    ))
}

/// `ALTER {SCHEMA | DATABASE} name DEFAULT COLLATION name` of a schema the case created, which changes the collation only of the tables created in it afterwards; DuckDB is not told.
pub(crate) fn alter_object(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let alter = understood(
        payload,
        "alter_object",
        &["kind", "name", "action", "operands"],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("alter_object")?;
    let kind = field(alter, "kind").as_str().unwrap_or_default();
    let action = field(alter, "action").as_str().unwrap_or_default();
    if !matches!(kind, "SCHEMA" | "DATABASE") || action != DEFAULT_COLLATION_PROPERTY {
        return Err(refused(
            "alter_object",
            format!("no rule converts ALTER {kind} ... {action}"),
        ));
    }
    let name = object_name(field(alter, "name"))?;
    let [collation] = list(alter, "operands") else {
        return Err(refused(
            "alter_object",
            "the DEFAULT COLLATION names no one collation".to_owned(),
        ));
    };
    let lower_case = collation_name(collation)?;
    let Some(schema) = catalog
        .schemas
        .iter_mut()
        .find(|schema| schema.name.eq_ignore_ascii_case(&name))
    else {
        return Err(refused(
            "alter_object",
            format!("this script doesn't create the schema `{name}`"),
        ));
    };
    schema.lower_case = lower_case;
    Ok(INERT_STATEMENT.to_owned())
}

/// Whether one schema property, `DEFAULT COLLATION name`, is UTF8_LCASE rather than UTF8_BINARY; any other property is refused.
fn default_collation(setting: &Value) -> Result<bool, Refusal> {
    let setting = understood(setting, "property", &["this", "value"])?;
    match field(setting, "this")
        .pointer("/var/this")
        .and_then(Value::as_str)
    {
        Some(DEFAULT_COLLATION_PROPERTY) => collation_name(field(setting, "value")),
        _ => Err(refused(
            "create_schema",
            "no rule converts this schema option".to_owned(),
        )),
    }
}

/// Whether the collation `node` names is UTF8_LCASE rather than UTF8_BINARY; no rule compares under another.
fn collation_name(node: &Value) -> Result<bool, Refusal> {
    let name = match node_kind(node) {
        Some(("identifier", payload)) => identifier(payload)?,
        _ => String::new(),
    };
    match name.to_ascii_uppercase().as_str() {
        LOWER_CASE_COLLATION => Ok(true),
        BINARY_COLLATION => Ok(false),
        _ => Err(refused(
            "create_schema",
            format!("no rule compares under the collation `{name}`"),
        )),
    }
}

/// `WITH DBPROPERTIES ('key' = 'value', ...)` of keys of the user's own, which nothing reads.
fn own_properties(listed: &Value) -> Result<(), Refusal> {
    let listed = understood(listed, "properties", &["expressions"])?;
    for item in list(listed, "expressions") {
        let own = match node_kind(item) {
            Some(("eq", pair)) => {
                string_literal(field_of(pair, "left")).is_some_and(own_key)
                    && string_literal(field_of(pair, "right")).is_some()
            }
            _ => false,
        };
        if !own {
            return Err(refused(
                "create_schema",
                "no rule shows what this schema property changes".to_owned(),
            ));
        }
    }
    Ok(())
}

/// The field `name` of a node's payload, or null.
fn field_of<'a>(payload: &'a Value, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}
