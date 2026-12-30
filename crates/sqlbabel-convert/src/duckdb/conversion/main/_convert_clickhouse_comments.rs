//! Convert a DuckDB case that comments on its own table to ClickHouse statements and a comment probe.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::_helpers::queries::clickhouse_effects::{Tables, converted};
use crate::duckdb::conversion::models::ConvertedEffect;

/// Convert the setup and statements in order, then read the comments of table `probe`, which the setup created.
pub(in crate::duckdb) fn convert_clickhouse_comments(
    (setup, statements): (&[Expression], &[Expression]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let log = ProvenanceLog::default();
    let (setup, tables) = converted(setup, Tables::default(), &log)?;
    if !tables.names().contains(&probe.to_ascii_lowercase()) {
        return Err(unsupported("probe table"));
    }
    let (statements, tables) = converted(statements, tables, &log)?;
    if statements.is_empty() {
        return Err(unsupported("effect"));
    }
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: vec![tables.comments(probe)?],
        provenance: log.finish(),
    })
}
