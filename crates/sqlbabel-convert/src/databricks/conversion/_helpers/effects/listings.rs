//! `SHOW` and `DESCRIBE` of what an effect case created, each as a DuckDB query returning the rows Databricks returns, under Databricks's column names; a fact DuckDB does not store, such as a comment on a schema or catalog, is the one the case wrote.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{Catalog, plain_name};
use crate::databricks::conversion::_helpers::effects::schemas::shown_schemas;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, refused, string_literal, understood,
};
use crate::databricks::conversion::constants::{DDL_RULE, SHOWN_CATALOG_COLUMN};

/// `SHOW` of the schemas, catalogs or tables the case created, by what it lists.
pub(crate) fn show(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("show")?;
    match payload
        .get("this")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "SCHEMAS" | "DATABASES" => shown_schemas(payload, catalog),
        "CATALOGS" => shown_catalogs(payload, catalog),
        "TABLES" => shown_tables(payload, catalog),
        kind => Err(refused("show", format!("no rule converts SHOW {kind}"))),
    }
}

/// `DESCRIBE` of a catalog the case created, by the object kind it names.
pub(crate) fn describe(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("describe")?;
    match payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "CATALOG" => described_catalog(payload, catalog),
        kind => Err(refused(
            "describe",
            format!("no rule converts DESCRIBE {kind}"),
        )),
    }
}

/// `SHOW CATALOGS LIKE 'name'` of one plain name the script creates, which matches that catalog alone, compared without case: DuckDB lists its attached database of that name.
fn shown_catalogs(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(payload, "show", &["this", "like", "like_keyword"])?;
    let name = match string_literal(field(show, "like")) {
        Some(pattern) => plain_name(pattern, "show")?,
        None => String::new(),
    };
    if !catalog
        .scripted_catalogs
        .iter()
        .any(|scripted| scripted.eq_ignore_ascii_case(&name))
    {
        return Err(refused(
            "show",
            "no rule converts SHOW CATALOGS but of LIKE one plain name the script creates"
                .to_owned(),
        ));
    }
    Ok(format!(
        "SELECT database_name AS \"{SHOWN_CATALOG_COLUMN}\" FROM duckdb_databases() \
         WHERE lower(database_name) = '{name}' ORDER BY 1"
    ))
}

/// `SHOW TABLES [{IN | FROM} [catalog.]schema] [LIKE 'pattern']` of the schema the session is in or one the case created: DuckDB lists the tables and views of that schema. A pattern is plain names and `*` wildcards, alternatives split by `|`, matched without case. A case with a temporary table is refused, as no recording shows where Databricks lists one.
fn shown_tables(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let show = understood(
        payload,
        "show",
        &[
            "this",
            "like",
            "like_keyword",
            "scope",
            "scope_kind",
            "scope_keyword",
        ],
    )?;
    if catalog.temporary_tables {
        return Err(refused(
            "show",
            "no recording shows where Databricks lists a temporary table".to_owned(),
        ));
    }
    let place = match field(show, "scope") {
        Value::Null => {
            "table_catalog = current_database() AND table_schema = current_schema()".to_owned()
        }
        scope => {
            let (owner, schema) = scope_name(scope)?;
            let owner = owner.or_else(|| {
                catalog
                    .position
                    .as_ref()
                    .and_then(|position| position.catalog.clone())
            });
            let key = match &owner {
                Some(owner) => format!("{owner}.{schema}"),
                None => schema.clone(),
            };
            if catalog.schema(&key).is_none() {
                return Err(refused(
                    "show",
                    format!("this script doesn't create the schema `{key}`"),
                ));
            }
            let database = match owner {
                Some(owner) => format!("'{owner}'"),
                None => "current_database()".to_owned(),
            };
            format!("table_catalog = {database} AND table_schema = '{schema}'")
        }
    };
    let like = match field(show, "like") {
        Value::Null => String::new(),
        pattern => format!(
            " AND regexp_full_match(lower(table_name), '({})')",
            table_pattern(pattern)?
        ),
    };
    Ok(format!(
        "SELECT table_schema AS \"database\", table_name AS \"tableName\", false AS \"isTemporary\" \
         FROM information_schema.tables WHERE {place}{like} ORDER BY 2"
    ))
}

/// `DESCRIBE CATALOG name` of a catalog the case created with a comment: its name as DuckDB lists it, the comment the case wrote, its owner, which a receipt writes as `<owner>`, and its type.
fn described_catalog(payload: &Value, catalog: &Catalog) -> Result<String, Refusal> {
    let describe = understood(payload, "describe", &["kind", "target", "short_form"])?;
    let name = match node_kind(field(describe, "target")) {
        Some(("identifier", target)) => plain_name(&identifier(target)?, "describe")?,
        _ => String::new(),
    };
    let Some(comment) = catalog
        .case_catalog(&name)
        .and_then(|described| described.comment.clone())
    else {
        return Err(refused(
            "describe",
            "no rule converts DESCRIBE CATALOG but of a catalog the case created with a comment"
                .to_owned(),
        ));
    };
    Ok(format!(
        "SELECT info_name, info_value FROM (VALUES \
         (1, 'Catalog Name', (SELECT database_name FROM duckdb_databases() WHERE database_name = '{name}')), \
         (2, 'Comment', '{}'), (3, 'Owner', current_user), (4, 'Catalog Type', 'Regular')) \
         AS facts(position, info_name, info_value) ORDER BY position",
        comment.replace('\'', "''")
    ))
}

/// The catalog and schema a `SHOW ... IN` scope names: `schema` or `catalog.schema`, each a plain name.
fn scope_name(scope: &Value) -> Result<(Option<String>, String), Refusal> {
    match node_kind(scope) {
        Some(("identifier", name)) => Ok((None, plain_name(&identifier(name)?, "show")?)),
        Some(("dot", dot)) => {
            let owner = match node_kind(dot.get("this").unwrap_or(&Value::Null)) {
                Some(("identifier", name)) => identifier(name)?,
                _ => String::new(),
            };
            Ok((
                Some(plain_name(&owner, "show")?),
                plain_name(
                    &identifier(dot.get("field").unwrap_or(&Value::Null))?,
                    "show",
                )?,
            ))
        }
        _ => Err(refused(
            "show",
            "no rule converts this SHOW scope".to_owned(),
        )),
    }
}

/// A `SHOW TABLES` pattern as a regular expression: lower-case letters, digits and `*` wildcards, alternatives split by `|`.
fn table_pattern(pattern: &Value) -> Result<String, Refusal> {
    let text = string_literal(pattern).unwrap_or_default();
    let plain = !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"*|".contains(&byte)
        });
    match plain {
        true => Ok(text.replace('*', ".*")),
        false => Err(refused(
            "show",
            format!("no rule converts the pattern `{text}`: only plain names, `*` and `|`"),
        )),
    }
}
