//! Convert row and catalogue snapshots in a private Databricks schema.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::inventory::inventory;
use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_inventory::convert_inventory;
use crate::duckdb::conversion::main::_convert_table_comments::convert_table_comments;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Bind table snapshots and their relation inventory or comments, in probe order.
pub fn analyze_catalogue_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[(&str, &str)],
) -> Result<ConvertedEffect, Refusal> {
    let &[("table", rows), ("comments", comments)] = probes else {
        return convert_inventory(inventory(setup, statements, probes));
    };
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_table_comments(trees.split_at(setup.len()), (rows, comments))
}
