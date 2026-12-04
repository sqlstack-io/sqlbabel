//! Collations an effect case creates from "C" or "POSIX", which sort text by its bytes as DuckDB does: DuckDB holds nothing for them, and a `COLLATE` of one reads its base collation in its place.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{Catalog, Collation, object_name};
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, of_statement, refused, understood,
};
use crate::postgres::conversion::constants::{
    BUILT_IN_COLLATIONS, BYTE_COLLATIONS, BYTE_PROVIDERS, CATALOG_SCHEMA, CODE_POINT_COLLATION,
    CREATE_COLLATION_FROM_SYNTAX, KEPT_DEFINITIONS, PUBLIC_SCHEMA,
};

/// A refusal of the collation statement `node`, such as `create_object`, for `reason`.
fn unconverted(node: &str, reason: &str) -> Refusal {
    refused(node, reason.to_owned())
}

/// A collation's name as the catalog keeps it: `schema.name`, or `name` in `public`.
fn kept(name: &str) -> &str {
    name.strip_prefix(PUBLIC_SCHEMA)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(name)
}

/// The text of a collation property's value: a string, a word or a name, as `'C'`, `libc` and `"C"` are written.
fn property_text(value: &Value) -> Option<&str> {
    let (kind, payload) = node_kind(value)?;
    let key = match kind {
        "literal" => "value",
        "var" => "this",
        _ => "name",
    };
    payload.get(key)?.as_str()
}

/// The byte collation, "C" or "POSIX", a `CREATE COLLATION`'s properties copy, ucs_basic read as "C", or name as their locale with the libc or builtin provider, deterministic.
fn byte_base(properties: &[Value]) -> Result<String, Refusal> {
    let mut base: Option<String> = None;
    for property in properties {
        let key = property
            .get("name")
            .and_then(|name| name.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let text = property
            .get("value")
            .and_then(property_text)
            .unwrap_or_default();
        let text = text
            .strip_prefix(CATALOG_SCHEMA)
            .and_then(|rest| rest.strip_prefix('.'))
            .unwrap_or(text);
        let from = matches!(key.as_str(), "from");
        let byte = BYTE_COLLATIONS.contains(&text) || (from && text == CODE_POINT_COLLATION);
        match key.as_str() {
            "from" | "locale" | "lc_collate" | "lc_ctype" if byte => {
                let text = match text == CODE_POINT_COLLATION {
                    true => BYTE_COLLATIONS[0],
                    false => text,
                };
                if base.as_deref().is_some_and(|known| known != text) {
                    return Err(unconverted(
                        "create_object",
                        "no rule converts a collation whose locale parts differ",
                    ));
                }
                base = Some(text.to_owned());
            }
            "from" | "locale" | "lc_collate" | "lc_ctype" => {
                return Err(unconverted(
                    "create_object",
                    &format!(
                        "no rule converts a collation of locale `{text}`, which sorts other than by bytes"
                    ),
                ));
            }
            "provider" if BYTE_PROVIDERS.contains(&text.to_ascii_lowercase().as_str()) => {}
            "deterministic" if text.eq_ignore_ascii_case("true") => {}
            key => {
                return Err(unconverted(
                    "create_object",
                    &format!("no rule converts the collation property {key} = {text}"),
                ));
            }
        }
    }
    base.ok_or_else(|| unconverted("create_object", "the collation names no locale"))
}

/// Refused where `name` could name another collation than the case's: one of a schema the case did not create, one PostgreSQL's catalogue may hold, which its search path finds first, or one the case already created.
fn free(node: &str, name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    let (schema, plain) = name.split_once('.').unwrap_or((PUBLIC_SCHEMA, name));
    if schema != PUBLIC_SCHEMA && !catalog.schemas.iter().any(|known| known == schema) {
        return Err(unconverted(
            node,
            &format!(
                "this script doesn't create schema `{schema}`, which PostgreSQL refuses to put a collation in"
            ),
        ));
    }
    let lower = plain.chars().all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
    });
    if !lower || BUILT_IN_COLLATIONS.contains(&plain) {
        return Err(unconverted(
            node,
            &format!(
                "PostgreSQL's catalogue may hold a collation `{plain}`, which its search path finds before the script's"
            ),
        ));
    }
    match catalog.collations.iter().any(|known| known.name == name) {
        true => Err(unconverted(
            node,
            &format!(
                "a collation the script created is already called `{name}`, which PostgreSQL refuses"
            ),
        )),
        false => Ok(()),
    }
}

/// `CREATE COLLATION name FROM "C"` or `(locale = 'C')`, or of "POSIX": nothing runs on DuckDB, and the catalog gains the collation; refused for any other locale, provider or nondeterministic collation.
pub(crate) fn create_collation(
    payload: &Value,
    catalog: &Catalog,
) -> Result<(String, Option<Collation>), Refusal> {
    let object = understood(
        payload,
        "create_object",
        &["kind", "name", "properties", "if_not_exists"],
    )?;
    let name = object_name(field(object, "name"))?;
    let from = list(object, "properties").iter().any(|property| {
        property
            .get("name")
            .and_then(|name| name.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|key| key.eq_ignore_ascii_case("from"))
    });
    let keyed = |refusal: Refusal| match from {
        true => of_statement(refusal, CREATE_COLLATION_FROM_SYNTAX),
        false => refusal,
    };
    let base = byte_base(list(object, "properties")).map_err(keyed)?;
    if flag(object, "if_not_exists") && catalog.collations.iter().any(|known| known.name == name) {
        return Ok((skipped("CREATE COLLATION IF NOT EXISTS"), None));
    }
    free("create_object", &name, catalog).map_err(keyed)?;
    Ok((
        skipped("CREATE COLLATION"),
        Some(Collation {
            name,
            base,
            used: false,
        }),
    ))
}

/// `ALTER COLLATION name RENAME TO new` or `SET SCHEMA schema` of a collation the case created: nothing runs on DuckDB, and the catalog keeps it under its new name; any other alteration, or of another collation, is refused.
pub(crate) fn alter_collation(
    name: &str,
    alter: &Payload,
    catalog: &Catalog,
) -> Result<(String, Vec<Collation>), Refusal> {
    let name = kept(name);
    let mut collations = catalog.collations.clone();
    let Some(index) = collations.iter().position(|known| known.name == name) else {
        return Err(unconverted(
            "alter_object",
            &format!(
                "this script doesn't define collation `{name}`, which PostgreSQL alters only for its owner"
            ),
        ));
    };
    if collations[index].used {
        return Err(unconverted(
            "alter_object",
            &format!(
                "a definition the script kept reads collation `{name}`, which a function body reads again by its new name"
            ),
        ));
    }
    let (schema, plain) = match name.split_once('.') {
        Some((schema, plain)) => (Some(schema), plain),
        None => (None, name),
    };
    let target = match (field(alter, "action").as_str(), list(alter, "operands")) {
        (Some("RENAME"), [new]) => {
            let new = identifier(node_kind(new).map_or(new, |(_, payload)| payload))?;
            match schema {
                Some(schema) => format!("{schema}.{new}"),
                None => new,
            }
        }
        (Some("SET SCHEMA"), [schema]) => {
            match identifier(node_kind(schema).map_or(schema, |(_, payload)| payload))?.as_str() {
                PUBLIC_SCHEMA => plain.to_owned(),
                schema => format!("{schema}.{plain}"),
            }
        }
        (action, _) => {
            return Err(unconverted(
                "alter_object",
                &format!(
                    "no rule converts ALTER COLLATION {}",
                    action.unwrap_or_default()
                ),
            ));
        }
    };
    if target == name {
        return Err(unconverted(
            "alter_object",
            "PostgreSQL refuses to rename or move a collation to the name it has",
        ));
    }
    free("alter_object", &target, catalog)?;
    collations[index].name = target;
    Ok((skipped("ALTER COLLATION"), collations))
}

/// `DROP COLLATION [IF EXISTS] name, ...` of collations the case created: nothing runs on DuckDB, and the catalog drops them; refused with `CASCADE`, for one a kept definition reads, which PostgreSQL refuses to drop, and for one the case did not create.
pub(crate) fn drop_collation(
    object: &Payload,
    catalog: &Catalog,
) -> Result<(String, Vec<Collation>), Refusal> {
    if flag(object, "cascade") {
        return Err(unconverted(
            "drop_object",
            "no rule converts DROP COLLATION ... CASCADE, which drops what reads the collation",
        ));
    }
    let names: Vec<String> = match list(object, "objects") {
        [] => vec![object_name(field(object, "name"))?],
        listed => listed
            .iter()
            .map(|item| identifier(node_kind(item).map_or(item, |(_, payload)| payload)))
            .collect::<Result<_, _>>()?,
    };
    let mut collations = catalog.collations.clone();
    for name in &names {
        let name = kept(name);
        match collations.iter().position(|known| known.name == name) {
            Some(index) if collations[index].used => {
                return Err(unconverted(
                    "drop_object",
                    &format!(
                        "a definition the script kept reads collation `{name}`, which PostgreSQL refuses to drop"
                    ),
                ));
            }
            Some(index) => {
                collations.remove(index);
            }
            None => {
                return Err(unconverted(
                    "drop_object",
                    &format!(
                        "this script doesn't define collation `{name}`, which PostgreSQL drops only for its owner"
                    ),
                ));
            }
        }
    }
    Ok((skipped("DROP COLLATION"), collations))
}

/// `node` with each `COLLATE` of a collation the case created reading its base collation instead, and the case's collations with each one a kept definition reads marked used: a view, function or prepared statement, after which a rename or drop of the collation is refused, as PostgreSQL refuses one or reads the new name where DuckDB holds the base.
pub(crate) fn collated(node: &Value, catalog: &Catalog) -> (Value, Vec<Collation>) {
    let keeps = node_kind(node).is_some_and(|(kind, _)| KEPT_DEFINITIONS.contains(&kind));
    let (rewritten, read) = rewrite(node, &catalog.collations);
    let collations: Vec<Collation> = catalog
        .collations
        .iter()
        .map(|collation| Collation {
            used: collation.used || (keeps && read.contains(&collation.name)),
            ..collation.clone()
        })
        .collect();
    (rewritten, collations)
}

/// `node` with each `COLLATE` of one of `collations` reading its base, and the names of those it read.
fn rewrite(node: &Value, collations: &[Collation]) -> (Value, Vec<String>) {
    let mut read: Vec<String> = Vec::new();
    let rewritten = match node {
        Value::Object(fields) => {
            let mut rewritten = serde_json::Map::new();
            for (key, value) in fields {
                let (value, names) = rewrite(value, collations);
                read.extend(names);
                rewritten.insert(key.clone(), value);
            }
            if let Some(Value::Object(collation)) = rewritten.get_mut("collation")
                && let Some(name) = collation.get("collation").and_then(Value::as_str)
                && let Some(known) = collations.iter().find(|known| known.name == kept(name))
            {
                read.push(known.name.clone());
                collation.insert("collation".to_owned(), Value::String(known.base.clone()));
                collation.insert("double_quoted".to_owned(), Value::Bool(true));
            }
            Value::Object(rewritten)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| {
                    let (item, names) = rewrite(item, collations);
                    read.extend(names);
                    item
                })
                .collect(),
        ),
        other => other.clone(),
    };
    (rewritten, read)
}
