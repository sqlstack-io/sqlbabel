//! `marked`: a step's lowering with its site and operands marked, for the reader that computes it.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::sites::marking::{closed, opened};
use crate::steps::main::all_steps::all_steps;

/// The registered step `id`'s DuckDB lowering over `operands` of `types` (empty for a step of fixed types), each operand marked and the whole marked as one site of the step; refuses an id never registered or the wrong number of operands.
pub fn marked(
    id: &str,
    operands: &[&str],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .ok_or_else(|| format!("no step {id} is registered"))?;
    let (site, operands) = opened(step, operands, types, log)?;
    Ok(closed(site, &(step.lowering)(&operands, types, log)?, log))
}
