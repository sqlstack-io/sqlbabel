//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use crate::analysis::main::check_clauses::check_clauses;
use std::collections::BTreeSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::effects::catalog::Catalog;
use crate::sqlite::conversion::_helpers::effects::probes::duckdb_probe;
use crate::sqlite::conversion::_helpers::effects::statements::effect_statement;
use crate::sqlite::conversion::_helpers::support::parameters::named_bindings;
use crate::sqlite::conversion::_helpers::support::tree::refused;
use crate::sqlite::conversion::models::{ConvertedEffect, EffectProbe};
use crate::sqlite::conversion::types::SourcedStatement;

/// Converts the setup, then the statements under test, each knowing the tables the ones before it defined; each tree comes with its SQLite text. Each statement takes the `bindings` whose markers it names, and a binding no statement names refuses.
pub(crate) fn convert_effect(
    (setup, statements): (&[SourcedStatement], &[SourcedStatement]),
    probes: &[EffectProbe],
    bindings: &[(String, String)],
) -> Result<ConvertedEffect, Refusal> {
    for (tree, _) in setup.iter().chain(statements) {
        check_clauses(tree)?;
    }
    let log = ProvenanceLog::default();
    let mut catalog = Catalog::default();
    let mut named: BTreeSet<String> = BTreeSet::new();
    let setup = converted(setup, bindings, (&mut catalog, &log, &mut named))?;
    let statements = converted(statements, bindings, (&mut catalog, &log, &mut named))?;
    if let Some((marker, _)) = bindings.iter().find(|(marker, _)| !named.contains(marker)) {
        return Err(refused(
            "parameter",
            format!("a value is bound to {marker}, which no statement names"),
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

/// `trees` as DuckDB SQL in order, each with the `bindings` it names, whose markers join `named`.
fn converted(
    trees: &[SourcedStatement],
    bindings: &[(String, String)],
    (catalog, log, named): (&mut Catalog, &ProvenanceLog, &mut BTreeSet<String>),
) -> Result<Vec<String>, Refusal> {
    let mut sql: Vec<String> = Vec::new();
    for (tree, source) in trees {
        let bound = named_bindings(source, bindings)?;
        for (marker, _) in &bound {
            named.insert(marker.clone());
        }
        sql.push(effect_statement(
            (tree, source),
            &bound,
            (&mut *catalog, log),
        )?);
    }
    Ok(sql)
}
