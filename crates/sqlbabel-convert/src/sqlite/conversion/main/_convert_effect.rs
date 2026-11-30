//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::Catalog;
use crate::sqlite::conversion::_helpers::effects::probes::duckdb_probe;
use crate::sqlite::conversion::_helpers::effects::statements::effect_statement;
use crate::sqlite::conversion::models::{ConvertedEffect, EffectProbe};
use crate::sqlite::conversion::types::SourcedStatement;

/// Converts the setup, then the statements under test, each knowing the tables the ones before it defined; each tree comes with its SQLite text.
pub(crate) fn convert_effect(
    (setup, statements): (&[SourcedStatement], &[SourcedStatement]),
    probes: &[EffectProbe],
) -> Result<ConvertedEffect, Refusal> {
    let log = ProvenanceLog::default();
    let mut catalog = Catalog::default();
    let mut converted = |trees: &[SourcedStatement]| -> Result<Vec<String>, Refusal> {
        trees
            .iter()
            .map(|(tree, source)| effect_statement((tree, source), (&mut catalog, &log)))
            .collect()
    };
    let setup = converted(setup)?;
    let statements = converted(statements)?;
    let probes: Vec<String> = probes.iter().map(duckdb_probe).collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup,
        statements,
        probes,
        provenance: log.finish(),
    })
}
