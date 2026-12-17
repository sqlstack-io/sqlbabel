//! Row mutations on a single unconstrained table created by the case.

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, mutation, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::models::ConvertedEffect;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

/// Bind all reads and writes to the same fixture table.
pub(in crate::duckdb) fn convert_databricks_effect(
    (setup, statements): (&[Expression], &[Expression]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
    let Some((first, seed)) = setup.split_first() else {
        return Err(unsupported("the case must create the table it changes"));
    };
    let (table, input, sql) = setup_table(first)?;
    if !matches!(probes, [probe] if probe.eq_ignore_ascii_case(&table)) || statements.is_empty() {
        return Err(unsupported("one probe must read the mutated table"));
    }
    let log = ProvenanceLog::default();
    let mut setup = vec![sql];
    for item in seed {
        let node = tree(item)?;
        let Some(seed_insert) = node.get("insert") else {
            return Err(unsupported(
                "after CREATE TABLE the setup can only insert rows into that table",
            ));
        };
        setup.push(insert(seed_insert, &table, &input, &log)?);
    }
    let statements = statements
        .iter()
        .map(|item| mutation(&tree(item)?, &table, &input, &log))
        .collect::<Result<_, _>>()?;
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}
