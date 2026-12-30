//! `convert_effect`: an effect case's setup, statements and probes as DuckDB SQL, or the first refusal.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::postgres::conversion::_helpers::effects::catalog::Catalog;
use crate::postgres::conversion::_helpers::effects::probes::duckdb_probe;
use crate::postgres::conversion::_helpers::effects::statements::{effect_statement, utility_of};
use crate::postgres::conversion::_helpers::support::tree::{quoted, refused};
use crate::postgres::conversion::constants::{ROLLBACK_TO, TABLES_PROBE, TRANSACTION_STARTS};
use crate::postgres::conversion::models::{ConvertedEffect, EffectProbe};

/// Converts the setup, then the statements under test, the whole script read first for a rollback to a savepoint and for an explicit transaction, each knowing what the ones before it defined; a serial's sequence is created before its table, in the same converted statement when the table is under test.
pub(crate) fn convert_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[EffectProbe],
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let log = ProvenanceLog::default();
    let mut catalog = Catalog {
        partial_rollback: setup
            .iter()
            .chain(statements)
            .any(|tree| utility_of(&[ROLLBACK_TO], tree)),
        explicit_transaction: setup
            .iter()
            .chain(statements)
            .any(|tree| utility_of(TRANSACTION_STARTS, tree)),
        ..Catalog::default()
    };
    let mut converted_setup: Vec<String> = Vec::new();
    for tree in setup {
        let sql = effect_statement(tree, (&mut catalog, &log))?;
        let sequences: Vec<String> = std::mem::take(&mut catalog.serial_sequences);
        converted_setup.extend(
            sequences
                .iter()
                .map(|name| format!("CREATE SEQUENCE {}", quoted(name))),
        );
        converted_setup.push(sql);
    }
    let mut converted_statements: Vec<String> = Vec::new();
    for tree in statements {
        let sql = effect_statement(tree, (&mut catalog, &log))?;
        let mut written: Vec<String> = std::mem::take(&mut catalog.serial_sequences)
            .iter()
            .map(|name| format!("CREATE SEQUENCE {}", quoted(name)))
            .collect();
        written.push(sql);
        converted_statements.push(written.join("; "));
    }
    if catalog.materialized_views
        && probes
            .iter()
            .any(|probe| probe.catalogue.as_deref() == Some(TABLES_PROBE))
    {
        return Err(refused(
            "probe",
            "no rule reads the tables probe in a script that creates a materialized view, which PostgreSQL's catalogue lists apart from its tables and DuckDB holds as one".to_owned(),
        ));
    }
    let converted_probes: Vec<String> =
        probes.iter().map(duckdb_probe).collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup: converted_setup,
        statements: converted_statements,
        probes: converted_probes,
        provenance: log.finish(),
    })
}
