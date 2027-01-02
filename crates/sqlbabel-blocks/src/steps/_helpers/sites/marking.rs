//! Marking a step site and its operands in the SQL a reader builds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::constants::{CLOSING, MARKER_CLOSE, MARKER_OPEN, OPERAND_TAG, SITE_TAG};
use crate::steps::models::{Step, StepTypes};

/// The same exact proof key for a typed descriptor and its recorded site.
pub(crate) fn typed_key(id: &str, families: &[String]) -> String {
    format!("{id}({})", families.join(","))
}

/// Registers a site of `step` over `operands` of `types`, or finds the one already over the same text, giving its index for [`closed`] and each operand marked, to pass to the step's block in place of the operand.
pub(crate) fn opened(
    step: &Step,
    operands: &[&str],
    types: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<(usize, Vec<String>), String> {
    if operands.len() != step.operands.len() {
        return Err(format!(
            "step {} takes {} operands, not {}",
            step.id,
            step.operands.len(),
            operands.len()
        ));
    }
    let families: Vec<String> = match step.types {
        StepTypes::Fixed => step.operands.iter().map(|o| o.ty.family()).collect(),
        StepTypes::Numbers => number_families(step, types)?,
    };
    Ok(mark_operands(step.id, families, operands, log))
}

/// Mark operands after the descriptor has validated their ordered types.
pub(crate) fn mark_operands(
    id: &str,
    families: Vec<String>,
    operands: &[&str],
    log: &ProvenanceLog,
) -> (usize, Vec<String>) {
    let site = log.marked_site(id, families, operands);
    let open = opening(log);
    let marked: Vec<String> = operands
        .iter()
        .enumerate()
        .map(|(k, sql)| {
            format!(
                "{open}{OPERAND_TAG}{site}.{k}{MARKER_CLOSE}{sql}{open}{CLOSING}{OPERAND_TAG}{site}.{k}{MARKER_CLOSE}"
            )
        })
        .collect();
    (site, marked)
}

/// `sql`, the lowering the step's block gave site `site`, marked as that site.
pub(crate) fn closed(site: usize, sql: &str, log: &ProvenanceLog) -> String {
    let open = opening(log);
    format!(
        "{open}{SITE_TAG}{site}{MARKER_CLOSE}{sql}{open}{CLOSING}{SITE_TAG}{site}{MARKER_CLOSE}"
    )
}

/// What opens every marker `log`'s conversion writes: the opening delimiter and the log's nonce.
pub(crate) fn opening(log: &ProvenanceLog) -> String {
    format!("{MARKER_OPEN}{}", log.step_nonce())
}

/// Each operand's concrete family, `number(p,s)`, for a NUMBER step whose lowering accepts `types`.
fn number_families(step: &Step, types: &[SnowflakeType]) -> Result<Vec<String>, String> {
    let families: Vec<String> = types
        .iter()
        .map(|ty| match ty {
            SnowflakeType::Number { precision, scale } => {
                Ok(format!("number({precision},{scale})"))
            }
            other => Err(format!(
                "step {} takes NUMBER operands, not {other}",
                step.id
            )),
        })
        .collect::<Result<_, String>>()?;
    if families.len() != step.operands.len() {
        return Err(format!("step {} needs the type of each operand", step.id));
    }
    let names: Vec<String> = (0..types.len()).map(|k| format!("c{k}")).collect();
    (step.lowering)(&names, types, &ProvenanceLog::default())?;
    Ok(families)
}
