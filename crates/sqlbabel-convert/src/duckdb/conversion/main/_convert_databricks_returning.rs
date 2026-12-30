//! One mutation whose returned rows and stored rows are observed separately.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::returning::returning;
use crate::duckdb::conversion::models::ConvertedEffect;
use sqlbabel_syntax::Expression;

/// An atomic block can read back a write on a managed Delta table.
pub(in crate::duckdb) fn convert_databricks_returning(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let ([create, seed @ ..], [statement], [probe]) = (setup, statements, probes) else {
        return Err(unsupported(
            "expected one returning write and one table probe",
        ));
    };
    let (table, input, sql) = setup_table(create)?;
    if !probe.eq_ignore_ascii_case(&table) {
        return Err(unsupported(
            "the probe must read the returning write's table",
        ));
    }
    let log = ProvenanceLog::default();
    let mut setup = vec![checked(format!(
        "{sql} TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')"
    ))?];
    for rows in seed {
        setup.push(insert(&tree(rows)?["insert"], &table, &input, &log)?);
    }
    let sql = returning(tree(statement)?, &table, &input, &log)?;
    Ok(ConvertedEffect {
        setup,
        statements: vec![sql],
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}
