//! Failures preparing recorded cases for conversion.

use sqlbabel_diagnostics::refusals::models::Refusal;

/// Retain typed function refusals until the caller chooses diagnostics or replay reasons.
#[derive(Debug)]
pub(crate) enum CasePreparationError {
    Invalid(String),
    Body(String, Vec<Refusal>),
    MissingRuntime,
}
