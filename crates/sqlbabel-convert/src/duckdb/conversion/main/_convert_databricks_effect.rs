//! Row mutations targeting a private table created by the case.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use crate::duckdb::conversion::_helpers::databricks::alterations::{alter_columns, rename_source};
use crate::duckdb::conversion::_helpers::databricks::checks::constrained;
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, mutation_table, mutations, seed_rows, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::enum_writes::enum_write;
use crate::duckdb::conversion::_helpers::databricks::files::copy_csv;
use crate::duckdb::conversion::_helpers::databricks::joined_mutations::joined_mutation;
use crate::duckdb::conversion::_helpers::databricks::prepared::prepared_inserts;
use crate::duckdb::conversion::_helpers::databricks::schemas::schema_writes;
use crate::duckdb::conversion::_helpers::databricks::statistics::statistics;
use crate::duckdb::conversion::_helpers::databricks::typed_updates::typed_update;
use crate::duckdb::conversion::_helpers::databricks::variables::variable_insert;
use crate::duckdb::conversion::_helpers::databricks::views::{table_as, view_mutations};
use crate::duckdb::conversion::_helpers::effects::sequences::sequence_writes;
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
    check_effect_clauses(setup, statements)?;
    let Some((first, seed)) = setup.split_first() else {
        return Err(unsupported("the case must create the table it changes"));
    };
    if let Some(effect) = constrained(first, seed, statements, probes)? {
        return Ok(effect);
    }
    let (table, input, sql) = mutation_table(first, seed, statements)?;
    if let ([initial, domain], [definition, write], [probe]) = (seed, statements, probes)
        && tree(definition)?.get("create_type").is_some()
        && tree(write)?.get("insert").is_some()
    {
        return enum_write(
            (table, input, sql),
            (initial, domain),
            (definition, write),
            probe,
        );
    }
    if !matches!(probes, [probe] if probe.eq_ignore_ascii_case(&table)) || statements.is_empty() {
        return Err(unsupported("one probe must read the mutated table"));
    }
    let log = ProvenanceLog::default();
    let mut setup = vec![sql];
    if let [rows, previous @ ..] = seed
        && matches!(statements[0], Expression::CreateSequence(_))
    {
        setup.push(insert(&tree(rows)?["insert"], &table, &input, &log)?);
        return sequence_writes(
            (previous, statements),
            (&table, &input.columns),
            (setup, log),
            ("", checked),
        );
    }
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
    setup: Vec<String>,
    log: ProvenanceLog,
) -> Result<ConvertedEffect, Refusal> {
    let (seed, prepared) = split_preparation(seed)?;
    let mut setup = seed_rows(seed, (&table, &input), setup, &log)?;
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
    } else if let Some(schema) = first.get("create_schema") {
        schema_writes(schema, &statements[1..], (&table, &input), &log)?
    } else if let Some(command) = first.get("utility_statement")
        && statements.len() == 1
    {
        vec![statistics(command, (&table, &input), &log)?]
    } else if let Some(create) = first.get("create_table")
        && !create["as_select"].is_null()
        && matches!(
            statements,
            [_] | [_, Expression::Insert(_)]
                | [
                    _,
                    Expression::DropTable(_),
                    Expression::CreateTable(_),
                    Expression::Insert(_)
                ]
        )
    {
        table_as(create, &statements[1..], (&table, &input), &log)?
    } else if let Some(copy) = first.get("copy")
        && statements.len() == 1
    {
        vec![copy_csv(copy, &table, &input)?]
    } else if first.get("set_statement").is_some() {
        variable_insert(statements, &table, &input, &log)?
    } else if first.get("alter_table").is_some() {
        let (create, converted) = alter_columns(statements, (&table, &input), &setup[0], &log)?;
        setup[0] = create;
        converted
    } else {
        let begin = first.get("transaction");
        if begin.is_some() {
            setup[0] = checked(format!(
                "{} TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')",
                setup[0]
            ))?;
        }
        mutations(begin, statements, (&table, &input), &log)?
    };
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}
