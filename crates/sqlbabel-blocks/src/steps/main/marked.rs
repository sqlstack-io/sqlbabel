//! `marked`: a step's lowering with its site and operands marked, for the reader that computes it.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::_helpers::marking::{closed, opened};
use crate::steps::main::all_steps::all_steps;

/// The SQL `lower` gives for the registered step `id` over `operands`, each operand passed to `lower` marked, and the whole marked as one site of the step; refuses an id never registered or the wrong number of operands.
pub fn marked(
    id: &str,
    operands: &[&str],
    log: &ProvenanceLog,
    lower: impl FnOnce(&[String]) -> String,
) -> Result<String, String> {
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .ok_or_else(|| format!("no step {id} is registered"))?;
    let (site, operands) = opened(step, operands, log)?;
    Ok(closed(site, &lower(&operands)))
}
