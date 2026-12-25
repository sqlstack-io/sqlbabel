//! Marking a step site and its operands in the SQL a reader builds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::constants::{CLOSING, MARKER_CLOSE, MARKER_OPEN, OPERAND_TAG, SITE_TAG};
use crate::steps::models::Step;

/// Registers a site of `step` over `operands`, or finds the one already over the same text, giving its index for [`closed`] and each operand marked, to pass to the step's block in place of the operand.
pub(crate) fn opened(
    step: &Step,
    operands: &[&str],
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
    let families: Vec<String> = step.operands.iter().map(|o| o.ty.family()).collect();
    let site = log.marked_site(step.id, families, operands);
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
    Ok((site, marked))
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
