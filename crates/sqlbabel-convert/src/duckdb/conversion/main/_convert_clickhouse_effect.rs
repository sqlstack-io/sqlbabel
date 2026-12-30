//! Convert a DuckDB case that creates and changes its own tables to ClickHouse statements.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::_helpers::queries::clickhouse_effects::{Tables, converted};
use crate::duckdb::conversion::models::ConvertedEffect;

/// Convert the setup and statements in order, then probe tables the setup created.
pub(in crate::duckdb) fn convert_clickhouse_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let log = ProvenanceLog::default();
    let (setup, tables) = converted(setup, Tables::default(), &log)?;
    let before: Vec<String> = tables.names();
    let (statements, tables) = converted(statements, tables, &log)?;
    let mut read: Vec<String> = Vec::new();
    for probe in probes {
        if !before.contains(&probe.to_ascii_lowercase()) {
            return Err(unsupported("probe table"));
        }
        read.push(tables.probe(probe)?);
    }
    if statements.is_empty() || read.is_empty() {
        return Err(unsupported("effect"));
    }
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: read,
        provenance: log.finish(),
    })
}
