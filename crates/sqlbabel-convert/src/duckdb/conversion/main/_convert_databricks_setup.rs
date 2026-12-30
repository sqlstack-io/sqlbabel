//! Bind a temporary input to its consuming query without creating target objects.

use crate::analysis::main::check_clauses::check_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{checked, tree};
use crate::duckdb::conversion::_helpers::databricks::metrics::metric;
use crate::duckdb::conversion::models::Converted;

/// Only a closed, read-only aggregate can consume the temporary relation.
pub(in crate::duckdb) fn convert_databricks_setup(
    setup: &Expression,
    sql: &Expression,
) -> Result<Converted, Refusal> {
    check_clauses(setup)?;
    check_clauses(sql)?;
    let create = tree(setup)?;
    let statement = tree(sql)?;
    let log = ProvenanceLog::default();
    let (sql, columns) = metric(&statement["select"], Some(&create["create_table"]), &log)?;
    Ok(Converted {
        sql: checked(sql)?,
        columns,
        setup: Vec::new(),
        warning: None,
        provenance: log.finish(),
    })
}
