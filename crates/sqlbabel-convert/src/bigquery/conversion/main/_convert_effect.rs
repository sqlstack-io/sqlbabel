//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::bigquery::conversion::_helpers::effects::catalog::Catalog;
use crate::bigquery::conversion::_helpers::effects::probes::duckdb_probe;
use crate::bigquery::conversion::_helpers::effects::statements::effect_statement;
use crate::bigquery::conversion::_helpers::support::tree::refused;
use crate::bigquery::conversion::constants::{MAX_TREE_DEPTH, PROBE_RULE};
use crate::bigquery::conversion::models::{ConvertedEffect, EffectProbe};

/// Converts the setup, then the statements under test, each knowing what the ones before it made; the probes read once every transaction has ended, as both engines then show committed state.
pub(crate) fn convert_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[EffectProbe],
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let log = ProvenanceLog::default();
    let mut catalog = Catalog::default();
    let mut converted = |trees: &[Expression]| -> Result<Vec<String>, Refusal> {
        let written = trees
            .iter()
            .map(|tree| {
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
                effect_statement(&node, (&mut catalog, &log))
            })
            .collect::<Result<Vec<String>, Refusal>>()?;
        match catalog.began.is_some() {
            true => Err(refused(
                "transaction",
                "the statements end inside an open transaction, so what they commit is unknown"
                    .to_owned(),
            )),
            false => Ok(written),
        }
    };
    let setup = converted(setup)?;
    let statements = converted(statements)?;
    let probes = {
        let _rule = log.rule(PROBE_RULE);
        probes
            .iter()
            .map(|probe| duckdb_probe(probe, &catalog))
            .collect::<Result<Vec<String>, Refusal>>()?
    };
    Ok(ConvertedEffect {
        setup,
        statements,
        probes,
        provenance: log.finish(),
    })
}
