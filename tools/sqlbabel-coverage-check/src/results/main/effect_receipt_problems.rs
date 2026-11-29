//! `effect_receipt_problems`: effect statements whose receipts are missing, stale, or of another shape than their case.

use std::path::Path;

use crate::formats::main::content_sha256::content_sha256;
use crate::results::constants::{EFFECT_RESULTS_DIR, PROBE_PHASES};
use crate::results::models::{EffectCitation, EffectReceiptParts, RecordedStatement};

/// Why each effect statement's receipt under `suite` is not a fresh one of its case, with every probe file it names.
pub fn effect_receipt_problems(statements: &[RecordedStatement], suite: &Path) -> Vec<String> {
    let results = suite.join(EFFECT_RESULTS_DIR);
    let mut problems: Vec<String> = Vec::new();
    for statement in statements {
        let Some(cited) = &statement.effect else {
            continue;
        };
        let label = format!(
            "{}: {EFFECT_RESULTS_DIR}/{}",
            statement.reference, statement.hash
        );
        if let Some(problem) = receipt_problem((&statement.hash, cited), &results) {
            problems.push(format!("{label}: {problem}"));
        }
    }
    problems
}

/// Why the receipt of case `hash` in `results` is not fresh for `cited`, if it is not.
fn receipt_problem((hash, cited): (&str, &EffectCitation), results: &Path) -> Option<String> {
    let path = results.join(format!("{hash}.effect.json"));
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Some("missing effect receipt".to_owned());
        }
        Err(error) => return Some(format!("{}: {error}", path.display())),
    };
    let receipt: EffectReceiptParts = match serde_json::from_slice(&text) {
        Ok(receipt) => receipt,
        Err(error) => return Some(format!("the effect receipt does not parse: {error}")),
    };
    let parts = [
        ("case", hash, receipt.case_hash.as_str()),
        (
            "statements",
            &cited.statements_sha256,
            &receipt.statements_sha256,
        ),
        ("setup", &cited.setup_sha256, &receipt.setup_sha256),
        ("probes", &cited.state_sha256, &receipt.state_sha256),
        (
            "session parameters",
            &cited.parameters_sha256,
            &receipt.parameters_sha256,
        ),
    ];
    if let Some((part, _, _)) = parts.iter().find(|(_, case, named)| case != named) {
        return Some(format!(
            "stale effect receipt: it names other {part} than the case"
        ));
    }
    if (receipt.outcomes.len(), receipt.probes.len()) != (cited.statements, cited.probes) {
        return Some(format!(
            "the effect receipt records {} statements and {} probes, the case has {} and {}",
            receipt.outcomes.len(),
            receipt.probes.len(),
            cited.statements,
            cited.probes
        ));
    }
    for (index, probe) in receipt.probes.iter().enumerate() {
        for (phase, rows) in PROBE_PHASES.iter().zip([&probe.before, &probe.after]) {
            let name = format!("{hash}.p{index}.{phase}.arrow");
            let found = match std::fs::read(results.join(&name)) {
                Ok(bytes) => content_sha256(&bytes),
                Err(error) => return Some(format!("{name}: {error}")),
            };
            if found != rows.arrow_sha256 {
                return Some(format!(
                    "stale effect receipt: {name} is not the file it names"
                ));
            }
        }
    }
    None
}
