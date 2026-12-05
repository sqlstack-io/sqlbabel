//! `results_baseline`: the outcomes a report holds, as `results-baseline.json` records them.

use std::collections::BTreeMap;

use crate::results::constants::{BASELINE_FORMAT, NOT_TRANSLATABLE_SUBJECT};
use crate::results::models::{ResultsBaseline, ResultsReport};

/// Every statement's outcome and every form's state in `report`, and the forms its signed not-translatable groups list.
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
        not_translatable: signed_listings(report),
    }
}

/// Each form a signed not-translatable group of `report` lists, with the group's id.
fn signed_listings(report: &ResultsReport) -> BTreeMap<String, String> {
    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    for group in &report.not_translatable {
        let subject = format!("{NOT_TRANSLATABLE_SUBJECT}{}", group.id);
        if report.signed_off.contains(&subject) {
            listed.extend(
                group
                    .forms
                    .iter()
                    .map(|form| (form.clone(), group.id.clone())),
            );
        }
    }
    listed
}
