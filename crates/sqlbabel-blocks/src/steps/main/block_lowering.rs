//! `block_lowering`: a step's DuckDB lowering as its block writes it now, over its operands' names.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::main::all_steps::all_steps;

/// The DuckDB SQL the registered step `id`'s block gives over operands written `{name}`, which a step proof must have run; `None` for an id never registered.
pub fn block_lowering(id: &str) -> Option<String> {
    let step = all_steps().iter().find(|step| step.id == id)?;
    let operands: Vec<String> = step
        .operands
        .iter()
        .map(|operand| format!("{{{}}}", operand.name))
        .collect();
    Some((step.lowering)(&operands, &ProvenanceLog::default()))
}
