//! `block_lowering`: a step's DuckDB lowering as its block writes it now, over its operands' names.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::macros::main::helper_statements::helper_statements;
use crate::steps::main::all_steps::all_steps;

/// The DuckDB SQL the registered step `id`'s block gives over operands written `{name}` of `types` (empty for a step of fixed types), which a step proof must have run; `None` for an id never registered or types outside the step.
pub fn block_lowering(id: &str, types: &[SnowflakeType]) -> Option<String> {
    let step = all_steps().iter().find(|step| step.id == id)?;
    let operands: Vec<String> = step
        .operands
        .iter()
        .map(|operand| format!("{{{}}}", operand.name))
        .collect();
    let Ok(lowering) = (step.lowering)(&operands, types, &ProvenanceLog::default()) else {
        return None;
    };
    if lowering.starts_with(&format!("sqlbabel.{}(", step.block)) {
        let setup = helper_statements(&[&lowering]);
        if setup.is_empty() {
            return None;
        }
        return Some(format!("{};\n{lowering}", setup.join(";\n")));
    }
    Some(lowering)
}
