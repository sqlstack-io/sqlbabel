//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::conversion::_helpers::effects::catalog::Catalog;
use crate::databricks::conversion::_helpers::effects::probes::duckdb_probe;
use crate::databricks::conversion::_helpers::effects::statements::effect_statement;
use crate::databricks::conversion::_helpers::support::tree::refused;
use crate::databricks::conversion::constants::{SESSION_PROBE, SESSION_START};
use crate::databricks::conversion::models::{ConvertedEffect, EffectProbe};

/// Converts the setup, then the statements under test, each knowing what the ones before it defined; the probes must read with no transaction open, as both engines then show committed state. A case probing the session starts DuckDB in the zone a Databricks session starts in.
pub(crate) fn convert_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[EffectProbe],
) -> Result<ConvertedEffect, Refusal> {
    let log = ProvenanceLog::default();
    let mut catalog = Catalog::default();
    let converted = |trees: &[Expression], catalog: &mut Catalog| -> Result<Vec<String>, Refusal> {
        let written: Vec<String> = trees
            .iter()
            .map(|tree| effect_statement(tree, (catalog, &log)))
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
    let statements = converted(statements, &mut catalog)?;
    let probes: Vec<String> = probes.iter().map(duckdb_probe).collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup,
        statements,
        probes,
        provenance: log.finish(),
    })
}
