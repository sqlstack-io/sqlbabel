//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use crate::analysis::main::check_clauses::check_clauses;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::conversion::_helpers::effects::catalog::{Catalog, Statement};
use crate::databricks::conversion::_helpers::effects::namespaces::scripted_names;
use crate::databricks::conversion::_helpers::effects::probes::duckdb_probe;
use crate::databricks::conversion::_helpers::effects::statements::{effect_statement, own_key};
use crate::databricks::conversion::_helpers::support::tree::refused;
use crate::databricks::conversion::constants::{
    DDL_RESULT, LISTING_UTILITIES, RETURNED_STATEMENTS, RETURNED_UTILITIES, SESSION_PROBE,
    SESSION_START, TABLES_PROBE, UTILITY_KIND,
};
use crate::databricks::conversion::main::_setting_key::setting_key;
use crate::databricks::conversion::models::{ConvertedEffect, EffectProbe};
use crate::databricks::statement_keys::constants::QUERY_TAGS_KEY;

/// Converts the setup, then the statements under test, each knowing what the ones before it defined; the probes must read with no transaction open, as both engines then show committed state. A case probing the session starts DuckDB in the zone a Databricks session starts in. In a `returning` case each statement under test also returns what Databricks returns for it.
pub(crate) fn convert_effect(
    (setup, statements): (&[Statement<'_>], &[Statement<'_>]),
    probes: &[EffectProbe],
    returning: bool,
) -> Result<ConvertedEffect, Refusal> {
    for (tree, _) in setup.iter().chain(statements) {
        check_clauses(tree)?;
    }
    let log = ProvenanceLog::default();
    let (scripted_schemas, scripted_catalogs) =
        scripted_names(setup.iter().chain(statements).map(|(tree, _)| tree))?;
    let mut catalog = Catalog {
        scripted_schemas,
        scripted_catalogs,
        ..Catalog::default()
    };
    let converted =
        |trees: &[Statement<'_>], catalog: &mut Catalog| -> Result<Vec<String>, Refusal> {
            let written: Vec<String> = trees
                .iter()
                .map(|(tree, source)| {
                    let sql = effect_statement(tree, (catalog, &log))?;
                    if catalog.position.is_none()
                        && let Some((name, query)) = view_source(tree, source)
                        && let Ok(relation) = catalog.relation_mut(name)
                        && relation.view
                    {
                        relation.view_source = Some(query.to_owned());
                    }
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
    if catalog
        .relations
        .iter()
        .any(|relation| relation.materialized)
        && probes
            .iter()
            .any(|probe| probe.catalogue.as_deref() == Some(TABLES_PROBE))
    {
        return Err(refused(
            "probe",
            "DuckDB lists the case's materialized view as a table, which Databricks lists otherwise"
                .to_owned(),
        ));
    }
    if probes.iter().any(|probe| {
        probe
            .table
            .as_deref()
            .and_then(|table| catalog.masked(table))
            .is_some()
    }) {
        return Err(refused(
            "probe",
            "a probe reads a masked table, which no recording shows Databricks returning to the probe".to_owned(),
        ));
    }
    let home = catalog.position.is_some();
    let probes: Vec<String> = probes
        .iter()
        .map(|probe| duckdb_probe(probe, home))
        .collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup,
        statements,
        probes,
        provenance: log.finish(),
    })
}

/// Only direct, single-column views have a recorded DDL layout. EXECUTE IMMEDIATE spans refer to an inner statement.
fn view_source<'a>(tree: &'a Expression, source: &'a str) -> Option<(&'a str, &'a str)> {
    let Expression::CreateView(view) = tree else {
        return None;
    };
    let Expression::Select(select) = &view.query else {
        return None;
    };
    let [Expression::Column(column)] = select.expressions.as_slice() else {
        return None;
    };
    if !view.columns.is_empty()
        || view.name.schema.is_some()
        || column.name.quoted
        || !source.is_ascii()
        || !source
            .split_whitespace()
            .next()?
            .eq_ignore_ascii_case("CREATE")
    {
        return None;
    }
    let span = select.span.0.as_ref()?;
    let query = source.get(span.start..span.end)?;
    if !matches!(source[span.end..].trim(), "" | ";") {
        return None;
    }
    Some((&view.name.name.name, query))
}

/// `sql` followed by the rows Databricks returns for `tree`: the empty `Result` of a schema, catalog or USE statement or a CREATE TABLE of columns. An INSERT, SHOW, DESCRIBE or SET of query tags returns its rows itself; any other statement is refused, as no rule shows what Databricks returns for it.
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
        "insert" | "show" | "describe" => Ok(sql),
        _ if RETURNED_STATEMENTS.contains(&kind) && !copied => Ok(format!("{sql}; {DDL_RESULT}")),
        "set_statement"
            if node
                .pointer("/set_statement/items")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().all(|item| {
                        setting_key(item.get("name").unwrap_or(&Value::Null))
                            == Some(QUERY_TAGS_KEY)
                    })
                }) =>
        {
            Ok(sql)
        }
        "utility_statement"
            if node
                .pointer(UTILITY_KIND)
                .and_then(Value::as_str)
                .is_some_and(|utility| LISTING_UTILITIES.contains(&utility)) =>
        {
            Ok(sql)
        }
        "utility_statement"
            if node
                .pointer(UTILITY_KIND)
                .and_then(Value::as_str)
                .is_some_and(|utility| RETURNED_UTILITIES.contains(&utility)) =>
        {
            Ok(format!("{sql}; {DDL_RESULT}"))
        }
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
