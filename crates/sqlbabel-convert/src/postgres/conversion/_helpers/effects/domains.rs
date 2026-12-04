//! Domains an effect case creates without constraints, which DuckDB holds as aliases of their base types.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Domain, column_type, object_name, written_name,
};
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, of_statement, refused, refused_syntax,
};
use crate::postgres::conversion::constants::{CREATE_DOMAIN_SYNTAX, CUSTOM_TYPE, PUBLIC_SCHEMA};
use crate::postgres::conversion::models::PostgresType;

/// A refusal of the domain statement `node`, such as `create_object`, for `reason`.
fn unconverted(node: &str, reason: &str) -> Refusal {
    refused(node, reason.to_owned())
}

/// A domain's name as the catalog keeps it: `schema.name`, or `name` in `public`.
fn kept(name: &str) -> &str {
    name.strip_prefix(PUBLIC_SCHEMA)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(name)
}

/// Refused where a type of the case already holds `name`, which PostgreSQL refuses, or its schema is one the case did not create or moved a view into.
fn free(node: &str, name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    if catalog.holds_type(name) {
        return Err(unconverted(
            node,
            &format!(
                "a type the script created is already called `{name}`, which PostgreSQL refuses"
            ),
        ));
    }
    catalog.unshadowing(name)?;
    match name.split_once('.') {
        Some((schema, _)) if !catalog.schemas.iter().any(|known| known == schema) => {
            Err(unconverted(
                node,
                &format!(
                    "this script doesn't create schema `{schema}`, which PostgreSQL refuses to put a domain in"
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// The DuckDB statement creating the alias `name` of `base`.
fn created(name: &str, base: PostgresType) -> String {
    format!(
        "CREATE TYPE {} AS {}",
        written_name(name),
        base.duckdb_name()
    )
}

/// `CREATE DOMAIN name AS type` as a DuckDB type alias, and the domain the catalog gains; refused with a constraint, default or collation, which PostgreSQL checks or applies on every write.
pub(crate) fn create_domain(
    object: &Payload,
    catalog: &Catalog,
) -> Result<(String, Domain), Refusal> {
    let name = object_name(field(object, "name"))?;
    let [operand] = list(object, "operands") else {
        return Err(refused_syntax(
            CREATE_DOMAIN_SYNTAX,
            "no rule converts a domain with a constraint, default or collation, which PostgreSQL checks or applies on every write".to_owned(),
        ));
    };
    let Some(("data_type", data_type)) = node_kind(operand) else {
        return Err(refused_syntax(
            CREATE_DOMAIN_SYNTAX,
            "the domain names no base type".to_owned(),
        ));
    };
    let (base, serial) = column_type(data_type)?;
    if serial {
        return Err(refused_syntax(
            CREATE_DOMAIN_SYNTAX,
            "PostgreSQL has no domain over a serial".to_owned(),
        ));
    }
    free("create_object", &name, catalog)
        .map_err(|refusal| of_statement(refusal, CREATE_DOMAIN_SYNTAX))?;
    let domain = Domain {
        name,
        base,
        used: false,
    };
    Ok((created(&domain.name, base), domain))
}

/// The index of the case's domain a column's type names, `None` where it names none.
pub(crate) fn domain_base(data_type: &Value, catalog: &Catalog) -> Option<usize> {
    if data_type.get("data_type").and_then(Value::as_str) != Some(CUSTOM_TYPE) {
        return None;
    }
    let name = kept(data_type.get("name")?.as_str()?);
    catalog
        .domains
        .iter()
        .position(|domain| domain.name == name)
}

/// `DROP DOMAIN [IF EXISTS] name, ...` as DuckDB's `DROP TYPE` of each alias, and the domains the case keeps; refused with `CASCADE`, which drops the columns that use one, for a domain a column was created with, which PostgreSQL refuses to drop, and for a name the case gave no domain.
pub(crate) fn drop_domain(
    object: &Payload,
    catalog: &Catalog,
) -> Result<(String, Vec<Domain>), Refusal> {
    if flag(object, "cascade") {
        return Err(unconverted(
            "drop_object",
            "no rule converts DROP DOMAIN ... CASCADE, which drops the columns that use the domain",
        ));
    }
    let if_exists = flag(object, "if_exists");
    let mut domains = catalog.domains.clone();
    let mut written: Vec<String> = Vec::new();
    for listed in list(object, "objects") {
        let name = match node_kind(listed) {
            Some(("data_type", data_type)) => {
                data_type.get("name").and_then(Value::as_str).map(kept)
            }
            _ => None,
        }
        .unwrap_or_default()
        .to_owned();
        match domains.iter().position(|domain| domain.name == name) {
            Some(index) if domains[index].used => {
                return Err(unconverted(
                    "drop_object",
                    &format!(
                        "a column the script created uses domain `{name}`, which PostgreSQL refuses to drop"
                    ),
                ));
            }
            Some(index) => {
                domains.remove(index);
                written.push(format!("DROP TYPE {}", written_name(&name)));
            }
            None if if_exists && !catalog.holds_type(&name) => {}
            None => {
                return Err(unconverted(
                    "drop_object",
                    &format!(
                        "this script doesn't define domain `{name}`, which PostgreSQL refuses to drop"
                    ),
                ));
            }
        }
    }
    match written.is_empty() {
        true => Err(unconverted(
            "drop_object",
            "no rule converts a DROP DOMAIN that drops nothing",
        )),
        false => Ok((written.join("; "), domains)),
    }
}

/// `ALTER DOMAIN name RENAME TO new` or `SET SCHEMA schema`, as DuckDB's `DROP TYPE` and `CREATE TYPE` of the alias, since a column holds the base type, and the domains the case keeps; any other alteration is refused.
pub(crate) fn alter_domain(
    name: &str,
    alter: &Payload,
    catalog: &Catalog,
) -> Result<(String, Vec<Domain>), Refusal> {
    let name = kept(name);
    let mut domains = catalog.domains.clone();
    let Some(index) = domains.iter().position(|domain| domain.name == name) else {
        return Err(unconverted(
            "alter_object",
            &format!("this script doesn't define domain `{name}`"),
        ));
    };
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
                    "no rule converts ALTER DOMAIN {}",
                    action.unwrap_or_default()
                ),
            ));
        }
    };
    if target == name {
        return Err(unconverted(
            "alter_object",
            "PostgreSQL refuses to rename or move a domain to the name it has",
        ));
    }
    free("alter_object", &target, catalog)?;
    let base = domains[index].base;
    domains[index].name.clone_from(&target);
    Ok((
        format!(
            "DROP TYPE {}; {}",
            written_name(name),
            created(&target, base)
        ),
        domains,
    ))
}
