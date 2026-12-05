//! `check_coverage`: every form's verdict, failing closed with a named reason.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::_helpers::contradictions::receipt_contradictions;
use crate::check::_helpers::forms::form_result;
use crate::check::_helpers::join::join;
use crate::check::_helpers::references::reference_problems;
use crate::check::_helpers::reviews::{current_exclusions, unexcluded_pages};
use crate::check::models::{CheckResult, FamilyContext, FormResult, Joined, LocalVerdict};
use crate::formats::models::{AdoptedReason, ReceiptEvidence, SyntaxCoverage};

/// Checks every catalogued form against `parse`, the current parser, built from `parser_tree`.
pub fn check_coverage(
    coverage: &SyntaxCoverage,
    parser_tree: Option<&str>,
    parse: &dyn Fn(&str) -> LocalVerdict,
) -> CheckResult {
    let joined: Joined = join(coverage, parse);
    let (excluded_forms, excluded_sources): (BTreeSet<String>, BTreeSet<String>) =
        current_exclusions(&coverage.reviews, &coverage.file_hashes, parser_tree);
    let mut forms: Vec<FormResult> = Vec::new();
    for (family, family_forms) in &coverage.catalogue {
        for form in family_forms {
            let context: FamilyContext = FamilyContext {
                joined: &joined,
                reviews: &coverage.reviews,
                hashes: &coverage.file_hashes,
                parser_tree,
                excluded: &excluded_forms,
            };
            forms.push(form_result(form, family, &context));
        }
    }
    let (contradicted, unjudged, orphaned_refusals) =
        receipt_contradictions(coverage, &joined.cases, parse);
    CheckResult {
        parser_tree: parser_tree.map(str::to_owned),
        forms,
        unexcluded_pages: unexcluded_pages(&coverage.sources, &excluded_sources),
        problems: reference_problems(coverage, &joined.forms),
        receipt_contradictions: contradicted,
        unjudged_receipts: unjudged,
        orphaned_refusals,
        adopted_former_orphans: coverage
            .adopted
            .iter()
            .filter(|row| row.reason == Some(AdoptedReason::FormerOrphan))
            .map(|row| row.case_id.clone())
            .collect(),
        suppressed: coverage.suppressed.clone(),
        receipts_by_evidence: evidence_counts(coverage),
        releases: joined
            .cases
            .iter()
            .filter(|(_, case)| !case.releases.is_empty())
            .map(|(id, case)| ((*id).to_owned(), case.releases.clone()))
            .collect(),
    }
}

/// How many receipts show each kind of evidence, by `evidence_label`.
fn evidence_counts(coverage: &SyntaxCoverage) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for receipt in &coverage.receipts {
        *counts
            .entry(ReceiptEvidence::label(receipt.evidence).to_owned())
            .or_default() += 1;
    }
    counts
}
