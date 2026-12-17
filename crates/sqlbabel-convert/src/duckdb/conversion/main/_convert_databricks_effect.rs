//! Row mutations targeting one unconstrained table created by the case.

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, mutation, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::joined_mutations::joined_mutation;
use crate::duckdb::conversion::models::ConvertedEffect;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

/// Bind all reads to fixture tables and all mutations to the probed table.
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
    if let ([initial, second, rows], [statement]) = (seed, statements)
        && tree(second)?.get("create_table").is_some()
    {
        setup.push(insert(&tree(initial)?["insert"], &table, &input, &log)?);
        let (source, columns, create) = setup_table(second)?;
        let rows = tree(rows)?;
        setup.push(create);
        setup.push(insert(&rows["insert"], &source, &columns, &log)?);
        let sql = joined_mutation(
            (&table, &input),
            (&source, &columns),
            &rows["insert"],
            &tree(statement)?,
        )?;
        return Ok(ConvertedEffect {
            setup,
            statements: vec![sql],
            probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
            provenance: log.finish(),
        });
    }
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
