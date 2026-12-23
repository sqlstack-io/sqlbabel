//! Convert a DuckDB case that creates and changes its own tables to ClickHouse statements.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::_helpers::queries::clickhouse_effects::{Tables, statement};
use crate::duckdb::conversion::models::ConvertedEffect;

/// Convert the setup and statements in order, then probe tables the setup created.
pub(in crate::duckdb) fn convert_clickhouse_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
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

/// Each statement as ClickHouse SQL, over the tables the ones before it left, and the tables after the last.
fn converted(
    items: &[Expression],
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(Vec<String>, Tables), Refusal> {
    let mut sql: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let (one, after) = statement(item, tables, log)?;
        sql.push(one);
        tables = after;
    }
    Ok((sql, tables))
}
