//! `marked`: a step's lowering with its site and operands marked, for the reader that computes it.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::_helpers::marking::{closed, opened};
use crate::steps::main::all_steps::all_steps;

/// The registered step `id`'s DuckDB lowering over `operands`, each operand marked and the whole marked as one site of the step; refuses an id never registered or the wrong number of operands.
pub fn marked(id: &str, operands: &[&str], log: &ProvenanceLog) -> Result<String, String> {
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .ok_or_else(|| format!("no step {id} is registered"))?;
    let (site, operands) = opened(step, operands, log)?;
    Ok(closed(site, &(step.lowering)(&operands, log), log))
}
