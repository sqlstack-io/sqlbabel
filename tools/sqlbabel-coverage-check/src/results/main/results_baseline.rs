//! `results_baseline`: the outcomes a report holds, as `results-baseline.json` records them.

use crate::results::constants::{BASELINE_FORMAT, CORRECTED_FORM_SUBJECT};
use crate::results::models::{ResultsBaseline, ResultsReport};

/// Every statement's outcome and every form's state in `report`, and its signed corrected forms.
pub fn results_baseline(report: &ResultsReport) -> ResultsBaseline {
    ResultsBaseline {
        format: BASELINE_FORMAT.to_owned(),
        statements: report.statement_outcomes.clone(),
        forms: report
            .form_results
            .iter()
            .map(|form| (form.id.clone(), form.state))
            .collect(),
        obligations: report.obligation_states.clone(),
        retired: report.retired_obligations.clone(),
        declared_refusals: report.declared_refusals.clone(),
        unreached_citations: Some(report.unreached_citations.iter().cloned().collect()),
        corrected_forms: report
            .corrected_forms
            .iter()
            .filter(|entry| {
                let subject = format!("{CORRECTED_FORM_SUBJECT}{}", entry.form);
                report.signed_off.contains(&subject)
            })
            .cloned()
            .collect(),
    }
}
