//! `convert_effect`: an effect case's setup, statements and probes as BigQuery SQL over the scratch datasets, or the first refusal.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_parse::bigquery::parse_strict;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::effects::catalog::{Catalog, object_name, path};
use crate::duckdb::conversion::_helpers::effects::sequences::{
    checked_sequence, sequence_destination, sequence_parts, sequence_writes,
};
use crate::duckdb::conversion::_helpers::effects::statements::effect_statement;
use crate::duckdb::conversion::_helpers::support::javascript::{called_helpers, ported};
use crate::duckdb::conversion::_helpers::support::tree::{refused, refused_function};
use crate::duckdb::conversion::constants::{
    DEFAULT_CATALOG, DEFAULT_DATASET, JAVASCRIPT_EFFECT_REFUSAL, JAVASCRIPT_VIEW_REFUSAL,
    MAX_TREE_DEPTH,
};
use crate::duckdb::conversion::models::{ConvertedEffect, DuckdbOptions};

/// Converts the setup, then the statements under test, each knowing the tables, views and schemas the ones before it made, then each probe: the rows of a table or view that exists both after the setup and after the statements, as the replay reads it before and after them.
pub(crate) fn convert_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[String],
    options: DuckdbOptions,
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let log = ProvenanceLog::default();
    if (!setup.is_empty() || probes.is_empty())
        && let Some((seed, previous, writes)) = sequence_parts(setup, statements)
    {
        let (initial, catalog) = converted(seed, Catalog::default(), (&log, options))?;
        let table = sequence_destination(&catalog, probes)?;
        let mut sequence = sequence_writes(
            (previous, writes),
            (&table.name, &table.columns),
            (initial, log),
            ("main.", checked_sequence),
        )?;
        sequence.probes.truncate(probes.len());
        if setup.is_empty() {
            sequence.statements.splice(..0, sequence.setup.drain(..));
        }
        return Ok(sequence);
    }
    let (setup, prepared) = converted(setup, Catalog::default(), (&log, options))?;
    let script = Catalog {
        scripted: true,
        begun: false,
        ..prepared.clone()
    };
    let (statements, finished) = converted(statements, script, (&log, options))?;
    if finished.transaction {
        return Err(refused(
            "transaction",
            "the statements leave a transaction open, which BigQuery rolls back when the script ends".to_owned(),
        ));
    }
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: converted_probes(probes, (&prepared, &finished))?,
        provenance: log.finish(),
    })
}

/// Each statement of `trees` as BigQuery SQL BigQuery's parser reads whole, and the catalog after them.
fn converted(
    trees: &[Expression],
    mut catalog: Catalog,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(Vec<String>, Catalog), Refusal> {
    let mut written: Vec<String> = Vec::new();
    for tree in trees {
        let depth = tree.tree_depth();
        if depth > MAX_TREE_DEPTH {
            return Err(Refusal {
                construct: None,
                location: None,
                category: RefusalCategory::ConversionBudget,
                reason: format!(
                    "the statement nests {depth} levels deep, beyond the {MAX_TREE_DEPTH} conversion accepts"
                ),
            });
        }
        let node = serde_json::to_value(tree).map_err(|error| {
            refused("statement", format!("the tree does not serialise: {error}"))
        })?;
        let (sql, next) = effect_statement(&node, &catalog, (log, options))?;
        match parse_strict(&sql) {
            Ok(parsed) if parsed.gaps.is_empty() && parsed.statements.len() == 1 => {
                if let Some((helper, _)) = called_helpers(&parsed.statements[0]).first() {
                    let reason = match tree {
                        Expression::CreateView(_) => JAVASCRIPT_VIEW_REFUSAL,
                        _ => JAVASCRIPT_EFFECT_REFUSAL,
                    };
                    return Err(refused_function(ported(helper), reason.to_owned()));
                }
            }
            _ => {
                return Err(refused(
                    "statement",
                    format!(
                        "the emitted BigQuery SQL is not one statement BigQuery's parser reads whole: {sql}"
                    ),
                ));
            }
        }
        written.push(sql);
        catalog = next;
    }
    Ok((written, catalog))
}

/// Read each probe's rows where it names a table or view in both catalogs.
fn converted_probes(
    probes: &[String],
    (before, after): (&Catalog, &Catalog),
) -> Result<Vec<String>, Refusal> {
    let probe_sql = |probe: &String| {
        let parts: Vec<serde_json::Value> = probe
            .split('.')
            .map(|part| serde_json::json!({ "name": part }))
            .collect();
        let names = parts
            .iter()
            .map(object_name)
            .collect::<Result<Vec<String>, Refusal>>()?;
        let (dataset, name) = match names.as_slice() {
            [name] => (DEFAULT_DATASET, name.as_str()),
            [dataset, name] => (dataset.as_str(), name.as_str()),
            [owner, dataset, name] if owner == DEFAULT_CATALOG => (dataset.as_str(), name.as_str()),
            _ => {
                return Err(refused(
                    "probe",
                    format!("the probe `{probe}` names no table of the case's own database"),
                ));
            }
        };
        match (before.find((dataset, name)), after.find((dataset, name))) {
            (Some(_), Some(_)) => Ok(format!("SELECT * FROM {}", path((dataset, name)))),
            _ => Err(refused(
                "probe",
                format!(
                    "the probe `{probe}` reads a table that does not exist both before and after the statements, as the replay reads it"
                ),
            )),
        }
    };
    probes.iter().map(probe_sql).collect()
}
