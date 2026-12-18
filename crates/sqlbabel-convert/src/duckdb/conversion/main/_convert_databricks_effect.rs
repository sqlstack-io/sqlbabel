//! Row mutations targeting one unconstrained table created by the case.

use crate::duckdb::conversion::_helpers::databricks::alterations::{alter_columns, rename_source};
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, mutation, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::joined_mutations::joined_mutation;
use crate::duckdb::conversion::_helpers::databricks::prepared::prepared_inserts;
use crate::duckdb::conversion::_helpers::databricks::typed_updates::typed_update;
use crate::duckdb::conversion::_helpers::databricks::variables::variable_insert;
use crate::duckdb::conversion::_helpers::databricks::views::view_mutations;
use crate::duckdb::conversion::_helpers::support::tree::understood;
use crate::duckdb::conversion::models::{ConvertedEffect, DatabricksInput};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

fn split_preparation(seed: &[Expression]) -> Result<(&[Expression], Option<&Expression>), Refusal> {
    match seed.split_last() {
        Some((last, rows)) if tree(last)?.get("prepare").is_some() => Ok((rows, Some(last))),
        _ => Ok((seed, None)),
    }
}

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
    if let [initial, second, rows] = seed
        && tree(second)?.get("create_table").is_some()
    {
        setup.push(insert(&tree(initial)?["insert"], &table, &input, &log)?);
        let (source, columns, create) = setup_table(second)?;
        let rows = tree(rows)?;
        setup.push(create);
        setup.push(insert(&rows["insert"], &source, &columns, &log)?);
        let statements = match statements {
            [statement] => vec![joined_mutation(
                (&table, &input),
                (&source, &columns),
                &rows["insert"],
                &tree(statement)?,
            )?],
            [rename, write] => {
                rename_source((&table, &input), (&source, &columns), (rename, write), &log)?
            }
            _ => {
                return Err(unsupported(
                    "expected a joined mutation or a renamed source",
                ));
            }
        };
        return Ok(ConvertedEffect {
            setup,
            statements,
            probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
            provenance: log.finish(),
        });
    }
    single_table((seed, statements), (table, input), setup, log)
}

fn single_table(
    (seed, statements): (&[Expression], &[Expression]),
    (table, input): (String, DatabricksInput),
    mut setup: Vec<String>,
    log: ProvenanceLog,
) -> Result<ConvertedEffect, Refusal> {
    let (seed, prepared) = split_preparation(seed)?;
    for item in seed {
        let node = tree(item)?;
        let Some(seed_insert) = node.get("insert") else {
            return Err(unsupported(
                "after CREATE TABLE the setup can only insert rows into that table",
            ));
        };
        setup.push(insert(seed_insert, &table, &input, &log)?);
    }
    let first = tree(&statements[0])?;
    let statements = if let Some(template) = prepared {
        let (view, writes) = prepared_inserts(template, statements, (&table, &input), &log)?;
        setup.push(view);
        writes
    } else if first.get("prepare").is_some() {
        let (view, mut writes) =
            prepared_inserts(&statements[0], &statements[1..], (&table, &input), &log)?;
        writes.insert(0, view);
        writes
    } else if first.get("create_function").is_some() || first.get("create_type").is_some() {
        typed_update((seed, statements), (&table, &input), &log)?
    } else if first.get("create_view").is_some() {
        view_mutations(statements, &table, &input, &log)?
    } else if first.get("set_statement").is_some() {
        variable_insert(statements, &table, &input, &log)?
    } else if first.get("alter_table").is_some() {
        let (create, converted) = alter_columns(statements, (&table, &input), &setup[0], &log)?;
        setup[0] = create;
        converted
    } else if let Some(begin) = first.get("transaction") {
        understood(begin, "transaction", &["mark"])?;
        let [_, body @ .., end] = statements else {
            return Err(unsupported("expected a complete transaction"));
        };
        if body.is_empty() || begin["mark"]["var"]["this"] != "BEGIN" {
            return Err(unsupported("expected BEGIN followed by a mutation"));
        }
        let end = tree(end)?;
        let finish = if let Some(commit) = end.get("commit") {
            understood(commit, "commit", &[])?;
            "COMMIT"
        } else {
            understood(&end["rollback"], "rollback", &[])?;
            "ROLLBACK"
        };
        setup[0] = checked(format!(
            "{} TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')",
            setup[0]
        ))?;
        let mut writes = vec![checked("BEGIN TRANSACTION".to_owned())?];
        for item in body {
            let node = tree(item)?;
            if node.get("truncate").is_some() {
                return Err(unsupported("TRUNCATE is outside transactional DML"));
            }
            writes.push(mutation(&node, &table, &input, &log)?);
        }
        writes.push(checked(finish.to_owned())?);
        writes
    } else {
        statements
            .iter()
            .map(|item| mutation(&tree(item)?, &table, &input, &log))
            .collect::<Result<_, _>>()?
    };
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}
