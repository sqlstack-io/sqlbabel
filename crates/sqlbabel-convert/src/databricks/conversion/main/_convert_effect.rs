//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::conversion::_helpers::effects::catalog::Catalog;
use crate::databricks::conversion::_helpers::effects::probes::duckdb_probe;
use crate::databricks::conversion::_helpers::effects::statements::{effect_statement, own_key};
use crate::databricks::conversion::_helpers::support::tree::refused;
use crate::databricks::conversion::constants::{
    CREATED_SCHEMA_NAME, DDL_RESULT, RETURNED_STATEMENTS, SESSION_PROBE, SESSION_START,
    TABLES_PROBE,
};
use crate::databricks::conversion::models::{ConvertedEffect, EffectProbe};

/// Converts the setup, then the statements under test, each knowing what the ones before it defined; the probes must read with no transaction open, as both engines then show committed state. A case probing the session starts DuckDB in the zone a Databricks session starts in. In a `returning` case each statement under test also returns what Databricks returns for it.
pub(crate) fn convert_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[EffectProbe],
    returning: bool,
) -> Result<ConvertedEffect, Refusal> {
    let log = ProvenanceLog::default();
    let mut scripted_schemas: Vec<String> = Vec::new();
    for tree in setup.iter().chain(statements) {
        scripted_schemas.extend(created_schema(tree)?);
    }
    let mut catalog = Catalog {
        scripted_schemas,
        ..Catalog::default()
    };
    let converted = |trees: &[Expression], catalog: &mut Catalog| -> Result<Vec<String>, Refusal> {
        let written: Vec<String> = trees
            .iter()
            .map(|tree| {
                let sql = effect_statement(tree, (catalog, &log))?;
                match catalog.returning {
                    true => returned(tree, sql),
                    false => Ok(sql),
                }
            })
            .collect::<Result<_, _>>()?;
        match catalog.in_transaction {
            true => Err(refused(
                "utility_statement",
                "the statements end inside an open transaction, so what they commit is unknown"
                    .to_owned(),
            )),
            false => Ok(written),
        }
    };
    let mut setup = converted(setup, &mut catalog)?;
    if probes
        .iter()
        .any(|probe| probe.catalogue.as_deref() == Some(SESSION_PROBE))
    {
        setup.insert(0, SESSION_START.to_owned());
    }
    catalog.returning = returning;
    let statements = converted(statements, &mut catalog)?;
    if catalog.temporary_tables
        && probes
            .iter()
            .any(|probe| probe.catalogue.as_deref() == Some(TABLES_PROBE))
    {
        return Err(refused(
            "probe",
            "DuckDB lists the case's temporary tables among its tables, which no recording shows Databricks listing"
                .to_owned(),
        ));
    }
    let probes: Vec<String> = probes.iter().map(duckdb_probe).collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup,
        statements,
        probes,
        provenance: log.finish(),
    })
}

/// The schema `tree` creates, when it is a CREATE SCHEMA or CREATE DATABASE.
fn created_schema(tree: &Expression) -> Result<Option<String>, Refusal> {
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    Ok(node
        .pointer(CREATED_SCHEMA_NAME)
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// `sql` followed by the rows Databricks returns for `tree`: the empty `Result` of a schema statement or a CREATE TABLE of columns. An INSERT returns its counts itself; any other statement is refused, as no rule shows what Databricks returns for it.
fn returned(tree: &Expression, sql: String) -> Result<String, Refusal> {
    let kind = tree.variant_name();
    let node = serde_json::to_value(tree)
        .map_err(|error| refused(kind, format!("the tree does not serialise: {error}")))?;
    let copied = ["as_select", "clone_source"].iter().any(|field| {
        node.pointer(&format!("/create_table/{field}"))
            .is_some_and(|value| !value.is_null())
    }) || node
        .pointer("/create_table/constraints")
        .and_then(Value::as_array)
        .is_some_and(|constraints| {
            constraints
                .iter()
                .any(|constraint| constraint.get("Like").is_some())
        });
    match kind {
        "insert" | "show" => Ok(sql),
        _ if RETURNED_STATEMENTS.contains(&kind) && !copied => Ok(format!("{sql}; {DDL_RESULT}")),
        _ => Err(own_key(
            refused(
                kind,
                format!("no rule returns the rows Databricks returns for a {kind} statement"),
            ),
            kind,
            &node,
        )),
    }
}
