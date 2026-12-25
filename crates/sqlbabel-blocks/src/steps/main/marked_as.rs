//! `marked_as`: a reader's own SQL marked as a step site where the step lowers its operands to exactly that SQL.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::main::all_steps::all_steps;
use crate::steps::main::marked::marked;

/// `sql`, which a reader computed itself over `operands` of `types`, marked as one site of step `id` when the step's DuckDB lowering of them is exactly `sql`; `None` otherwise, so the reader keeps `sql` unmarked.
pub fn marked_as(
    id: &str,
    (operands, types): (&[&str], &[SnowflakeType]),
    sql: &str,
    log: &ProvenanceLog,
) -> Option<String> {
    let step = all_steps().iter().find(|step| step.id == id)?;
    let owned: Vec<String> = operands
        .iter()
        .map(|operand| (*operand).to_owned())
        .collect();
    let Ok(same) = (step.lowering)(&owned, types, &ProvenanceLog::default()) else {
        return None;
    };
    if same != sql {
        return None;
    }
    let Ok(site) = marked(id, operands, types, log) else {
        return None;
    };
    Some(site)
}
