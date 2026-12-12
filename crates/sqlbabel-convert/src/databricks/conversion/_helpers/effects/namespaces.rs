//! The catalogs and schemas an effect case creates, drops and moves the session to: each a catalog DuckDB attaches in memory, or a schema of the case's catalog or of one the case created.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::conversion::_helpers::effects::catalog::{
    CaseCatalog, Catalog, Position, Schema, object_name, plain_name,
};
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, quoted, refused, string_literal, understood,
};
use crate::databricks::conversion::constants::{
    CREATE_CATALOG, CREATED_CATALOG_NAME, CREATED_SCHEMA_NAME, CREATED_SCHEMA_PARTS,
    DEFAULT_SCHEMA, EXISTING_CATALOGS, HOME_DATABASE, NAMESPACE_RULE, SCHEMA_NOT_EMPTY_ERROR,
    SCRIPT_ONLY_METADATA, UTILITY_KIND,
};
use crate::databricks::statement_keys::constants::CREATE_CATALOG_KEY;

/// `CREATE CATALOG name [COMMENT 'text']`, read from a utility statement's operands, as a DuckDB database attached in memory holding Databricks's `default` schema; DuckDB stores no comment, so the catalog keeps it, relying on script_only_metadata.
pub(crate) fn create_catalog(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(NAMESPACE_RULE);
    catalog.outside_transaction("utility_statement")?;
    let (name, comment) = match operands {
        [name] => (name, None),
        [name, option] if option_word(option) == Some("COMMENT") => {
            let text = string_literal(option.pointer("/property/value").unwrap_or(&Value::Null));
            match text {
                Some(text) => (name, Some(text.to_owned())),
                None => {
                    return Err(refused(
                        "utility_statement",
                        "the catalog's comment is no string literal".to_owned(),
                    ));
                }
            }
        }
        _ => {
            return Err(refused(
                "utility_statement",
                "no rule converts this CREATE CATALOG option".to_owned(),
            ));
        }
    };
    let name = catalog_name(name)?;
    if EXISTING_CATALOGS.contains(&name.as_str()) || catalog.case_catalog(&name).is_some() {
        return Err(refused(
            "utility_statement",
            format!("`{name}` exists, and Databricks raises an error DuckDB words otherwise"),
        ));
    }
    let sql = format!(
        "ATTACH ':memory:' AS {0}; CREATE SCHEMA {0}.{1}",
        quoted(&name),
        quoted(DEFAULT_SCHEMA)
    );
    catalog.schemas.push(Schema {
        name: format!("{name}.{DEFAULT_SCHEMA}"),
        lower_case: false,
        comment: None,
    });
    if comment.is_some() {
        log.divergence(
            SCRIPT_ONLY_METADATA,
            &format!("syntax:{CREATE_CATALOG_KEY}"),
        );
    }
    catalog.catalogs.push(CaseCatalog { name, comment });
    Ok(sql)
}

/// `DROP CATALOG name CASCADE` of a catalog the case created and the session is not in, read from a utility statement's operands, as DuckDB's DETACH; without CASCADE no recording shows what Databricks keeps.
pub(crate) fn drop_catalog(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(NAMESPACE_RULE);
    catalog.outside_transaction("utility_statement")?;
    let [name, cascade] = operands else {
        return Err(refused(
            "utility_statement",
            "no rule converts a DROP CATALOG without CASCADE".to_owned(),
        ));
    };
    if option_word(cascade) != Some("CASCADE") {
        return Err(refused(
            "utility_statement",
            "no rule converts this DROP CATALOG option".to_owned(),
        ));
    }
    let name = catalog_name(name)?;
    if catalog.case_catalog(&name).is_none() {
        return Err(refused(
            "utility_statement",
            format!("this script doesn't create the catalog `{name}`"),
        ));
    }
    if catalog
        .position
        .as_ref()
        .is_some_and(|position| position.catalog.as_deref() == Some(name.as_str()))
    {
        return Err(refused(
            "utility_statement",
            format!("the session is in `{name}`, which DuckDB does not detach"),
        ));
    }
    let prefix = format!("{name}.");
    catalog.catalogs.retain(|kept| kept.name != name);
    catalog
        .schemas
        .retain(|schema| !schema.name.starts_with(&prefix));
    catalog
        .relations
        .retain(|relation| !relation.name.starts_with(&prefix));
    Ok(format!("DETACH {}", quoted(&name)))
}

/// `DROP {SCHEMA | DATABASE} [IF EXISTS] name [CASCADE | RESTRICT]` of a schema the case created and the session is not in, in the catalog the session is in. Without CASCADE, a schema still holding a table, view or function fails as Databricks fails it.
pub(crate) fn drop_schema(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(
        payload,
        "drop_schema",
        &["name", "if_exists", "cascade", "restrict", "keyword"],
    )?;
    let _rule = log.rule(NAMESPACE_RULE);
    catalog.outside_transaction("drop_schema")?;
    let name = plain_name(&identifier(field(drop, "name"))?, "drop_schema")?;
    let owner = catalog
        .position
        .as_ref()
        .and_then(|position| position.catalog.clone());
    let (key, written) = match &owner {
        Some(owner) => (
            format!("{owner}.{name}"),
            format!("{}.{}", quoted(owner), quoted(&name)),
        ),
        None => (name.clone(), quoted(&name)),
    };
    if catalog.schema(&key).is_none() || name == DEFAULT_SCHEMA {
        return Err(refused(
            "drop_schema",
            format!("this script doesn't create the schema `{key}`"),
        ));
    }
    if catalog
        .position
        .as_ref()
        .is_some_and(|position| position.schema_key().eq_ignore_ascii_case(&key))
    {
        return Err(refused(
            "drop_schema",
            format!("the session is in `{key}`, which no recording shows Databricks dropping"),
        ));
    }
    let prefix = format!("{key}.");
    let held = catalog
        .relations
        .iter()
        .any(|relation| relation.name.starts_with(&prefix))
        || catalog
            .functions
            .iter()
            .any(|function| function.name.starts_with(&prefix));
    let cascade = flag(drop, "cascade");
    if held && !cascade {
        return Ok(format!(
            "SELECT error('{ARGUMENT_REJECTED}: {SCHEMA_NOT_EMPTY_ERROR} `{key}`')"
        ));
    }
    if held {
        catalog.unviewed("drop_schema", None)?;
    }
    catalog.schemas.retain(|schema| schema.name != key);
    catalog
        .relations
        .retain(|relation| !relation.name.starts_with(&prefix));
    catalog
        .functions
        .retain(|function| !function.name.starts_with(&prefix));
    Ok(format!(
        "DROP SCHEMA {}{written}{}",
        if flag(drop, "if_exists") {
            "IF EXISTS "
        } else {
            ""
        },
        if cascade { " CASCADE" } else { "" }
    ))
}

/// `USE CATALOG name` or `SET CATALOG name` of a catalog the case created, which moves the session to its `default` schema, and `USE [SCHEMA | DATABASE] name` of a schema the case created in the catalog the session is in. Unqualified names resolve where the session moved to from then on.
pub(crate) fn use_namespace(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let used = understood(
        payload,
        "use",
        &["kind", "this", "parts", "keyword", "string_name"],
    )?;
    let _rule = log.rule(NAMESPACE_RULE);
    catalog.outside_transaction("use")?;
    let [part] = list(used, "parts") else {
        return Err(refused(
            "use",
            "no rule converts a USE of a name of more than one part".to_owned(),
        ));
    };
    let name = plain_name(&identifier(part)?, "use")?;
    let position = match field(used, "kind").as_str() {
        Some("Catalog") => {
            if catalog.case_catalog(&name).is_none() {
                return Err(refused(
                    "use",
                    format!("this script doesn't create the catalog `{name}`"),
                ));
            }
            Position {
                catalog: Some(name),
                schema: DEFAULT_SCHEMA.to_owned(),
            }
        }
        None | Some("Schema" | "Database") => {
            let owner = catalog
                .position
                .as_ref()
                .and_then(|position| position.catalog.clone());
            let position = Position {
                catalog: owner,
                schema: name,
            };
            if catalog.schema(&position.schema_key()).is_none() {
                return Err(refused(
                    "use",
                    format!(
                        "this script doesn't create the schema `{}`",
                        position.schema_key()
                    ),
                ));
            }
            position
        }
        Some(kind) => {
            return Err(refused("use", format!("no rule converts USE {kind}")));
        }
    };
    let sql = format!(
        "USE {}.{}",
        quoted(position.catalog.as_deref().unwrap_or(HOME_DATABASE)),
        quoted(&position.schema)
    );
    catalog.position = Some(position);
    Ok(sql)
}

/// The name of a catalog, a plain name.
fn catalog_name(node: &Value) -> Result<String, Refusal> {
    let name = object_name(node)?;
    match name.contains('.') {
        true => Err(refused(
            "utility_statement",
            format!("`{name}` is no catalog name"),
        )),
        false => Ok(name),
    }
}

/// The words of a utility statement's option, such as `CASCADE` or `COMMENT`.
pub(crate) fn option_word(option: &Value) -> Option<&str> {
    option
        .pointer("/property/this/var/this")
        .and_then(Value::as_str)
}

/// The schemas and catalogs `trees` create by one plain name, in order, which SHOW may name before they exist.
pub(crate) fn scripted_names<'a>(
    trees: impl Iterator<Item = &'a Expression>,
) -> Result<(Vec<String>, Vec<String>), Refusal> {
    let (mut schemas, mut catalogs) = (Vec::new(), Vec::new());
    for tree in trees {
        let node = serde_json::to_value(tree).map_err(|error| {
            refused("statement", format!("the tree does not serialise: {error}"))
        })?;
        schemas.extend(created_name(&node, CREATED_SCHEMA_NAME, None));
        catalogs.extend(created_name(
            &node,
            CREATED_CATALOG_NAME,
            Some(CREATE_CATALOG),
        ));
    }
    Ok((schemas, catalogs))
}

/// The one plain name `node` creates at `pointer`: a schema of a CREATE SCHEMA or CREATE DATABASE named by one part, or with `utility`, a catalog of that utility statement.
fn created_name(node: &Value, pointer: &str, utility: Option<&str>) -> Option<String> {
    if utility.is_some_and(|kind| node.pointer(UTILITY_KIND).and_then(Value::as_str) != Some(kind))
        || node
            .pointer(CREATED_SCHEMA_PARTS)
            .and_then(Value::as_array)
            .is_some_and(|parts| parts.len() > 1)
    {
        return None;
    }
    node.pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
}
