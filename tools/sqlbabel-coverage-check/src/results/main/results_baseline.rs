//! `results_baseline`: the outcomes a report holds, as `results-baseline.json` records them.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::constants::{
    BASELINE_FORMAT, CORRECTED_FORM_SUBJECT, NOT_TRANSLATABLE_SUBJECT, RETIRED_STATEMENT_SUBJECT,
    RULE_CHANGE_SUBJECT,
};
use crate::results::models::{ResultsBaseline, ResultsReport};

/// Every statement's outcome and every form's state in `report`, its statements set aside by signed declared groups, the forms its signed not-translatable groups list, and its signed corrected forms.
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
        declared_convert_refusals: report.declared_convert_refusals.clone(),
        declared_obligation_cases: report.declared_obligation_cases.clone(),
        unreached_citations: Some(report.unreached_citations.iter().cloned().collect()),
        unsigned_signoffs: Some(report.unsigned_signoffs.iter().cloned().collect()),
        not_translatable: signed_listings(report),
        corrected_forms: report
            .corrected_forms
            .iter()
            .filter(|entry| {
                let subject = format!("{CORRECTED_FORM_SUBJECT}{}", entry.form);
                report.signed_off.contains(&subject)
            })
            .cloned()
            .collect(),
        rule_changes: report
            .rule_changes
            .iter()
            .filter(|entry| {
                let subject = format!("{RULE_CHANGE_SUBJECT}{}", entry.id);
                report.signed_off.contains(&subject)
            })
            .cloned()
            .collect(),
        retired_statements: signed_retirements(report),
    }
}

/// The statement keys a signed `retired-statements.toml` entry of `report` withdraws.
fn signed_retirements(report: &ResultsReport) -> BTreeSet<String> {
    report
        .retired_statements
        .iter()
        .filter(|entry| {
            let subject = format!("{RETIRED_STATEMENT_SUBJECT}{}", entry.key);
            report.signed_off.contains(&subject)
        })
        .map(|entry| entry.key.clone())
        .collect()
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
