//! Bind a column comment to its declared table and read back the full comment catalogue.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::alterations::column_comment;
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::models::ConvertedEffect;
use sqlbabel_syntax::Expression;

/// Observe the table and all its columns, including those with no comment.
pub(in crate::duckdb) fn convert_databricks_comments(
    (setup, statements): (&[Expression], &[Expression]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let ([create, seed @ ..], [comment]) = (setup, statements) else {
        return Err(unsupported("expected a setup table and one comment"));
    };
    let (table, input, create) = setup_table(create)?;
    if !table.eq_ignore_ascii_case(probe) {
        return Err(unsupported("the probe must read the commented table"));
    }
    let log = ProvenanceLog::default();
    let mut setup = vec![create];
    for row in seed {
        setup.push(insert(&tree(row)?["insert"], &table, &input, &log)?);
    }
    let sql = column_comment(&tree(comment)?["comment"], &table, &input)?;
    let filter = format!(
        "table_catalog = current_catalog() AND table_schema = current_schema() AND table_name = '{}'",
        table.to_ascii_lowercase()
    );
    let read = checked(format!(
        "SELECT '' AS field_name, `comment` AS remark FROM information_schema.tables WHERE {filter} UNION ALL SELECT column_name, `comment` FROM information_schema.columns WHERE {filter}"
    ))?;
    Ok(ConvertedEffect {
        setup,
        statements: vec![sql],
        probes: vec![read],
        provenance: log.finish(),
    })
}
