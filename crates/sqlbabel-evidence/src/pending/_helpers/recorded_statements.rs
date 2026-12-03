//! The statements the recorder runs for a case: its setup and, for an effect case, its statements and probes, each as the case's profile writes it.

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::models::LoadedCase;
use crate::dialects::main::evidence_profile::evidence_profile;
use crate::errors::EvidenceError;
use crate::pending::models::PendingEffect;

/// What the recorder runs for effect case `case`: its statements and its probes in the source engine's SQL; `None` for any other case.
pub(crate) fn pending_effect(case: &LoadedCase) -> Result<Option<PendingEffect>, EvidenceError> {
    let (Some(effect), Some(parts)) = (&case.effect, effect_parts(case)) else {
        return Ok(None);
    };
    let invalid =
        |reason: String| EvidenceError::InvalidCases(vec![format!("{}: {reason}", case.reference)]);
    let profile = evidence_profile(case.source_dialect).map_err(invalid)?;
    let run: Vec<String> = case
        .setup
        .iter()
        .chain(&effect.statements)
        .cloned()
        .collect();
    let probes = effect
        .state
        .iter()
        .map(|probe| profile.effect_probe_sql(probe, &run))
        .collect::<Result<Vec<String>, String>>()
        .map_err(invalid)?;
    let statements = effect
        .statements
        .iter()
        .map(|statement| profile.pending_statement(statement))
        .collect::<Result<Vec<String>, String>>()
        .map_err(invalid)?;
    Ok(Some(PendingEffect {
        statements,
        probes,
        returning: effect.returning,
        parts,
    }))
}

/// The setup the recorder runs for `case`: an effect case's as its profile writes it, any other case's as written.
pub(crate) fn pending_setup(case: &LoadedCase) -> Result<Vec<String>, EvidenceError> {
    if case.effect.is_none() {
        return Ok(case.setup.clone());
    }
    let invalid =
        |reason: String| EvidenceError::InvalidCases(vec![format!("{}: {reason}", case.reference)]);
    let profile = evidence_profile(case.source_dialect).map_err(invalid)?;
    case.setup
        .iter()
        .map(|statement| profile.pending_statement(statement))
        .collect::<Result<Vec<String>, String>>()
        .map_err(invalid)
}
