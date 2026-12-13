//! `verify_reverse_cases`: every DuckDB case's verdict, DuckDB's rows for its source SQL judged against BigQuery's recording of its conversion.

use std::collections::BTreeSet;

use rayon::iter::{IntoParallelRefIterator, ParallelIterator};

use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;
use sqlbabel_policy::policy::models::Policy;

use crate::audit::constants::EFFECT_RECEIPT_SUFFIX;
use crate::bigquery::reverse::_helpers::reverse_judge::{ReverseJudged, reverse_judge};
use crate::cases::models::{CaseRole, LoadedCase};
use crate::errors::EvidenceError;
use crate::results::main::recorded_hashes::recorded_hashes;
use crate::verify::main::relied_case_ulps::relied_case_ulps;
use crate::verify::main::claim_verdicts::claim_verdicts;
use crate::verify::models::{CaseVerdict, Verdict, VerifyInputs, VerifyReport};

/// Replays each case's DuckDB source and compares BigQuery's recording of its conversion; the replay cache, audit results and failure modes are not read.
pub fn verify_reverse_cases(inputs: VerifyInputs<'_>) -> Result<VerifyReport, EvidenceError> {
    let VerifyInputs {
        cases,
        results,
        policy,
        converter,
        claims,
        session_defaults,
        ..
    } = inputs;
    let judged: Vec<(ReverseJudged, &LoadedCase)> = cases
        .par_iter()
        .filter(|case| !matches!(case.role, CaseRole::EquivalenceCanonical { .. }))
        .map(|case| {
            let judged = reverse_judge(case, (results, session_defaults), policy, converter);
            (judged, case)
        })
        .collect();
    let keys: BTreeSet<&str> = judged
        .iter()
        .map(|(judged, ..)| judged.key.as_str())
        .collect();
    let unreferenced_results: Vec<String> = recorded_hashes(results)?
        .into_iter()
        .filter(|hash| {
            let stem = hash.strip_suffix(EFFECT_RECEIPT_SUFFIX).unwrap_or(hash);
            !keys.contains(stem)
        })
        .collect();
    let unproven_sessions = judged.iter().filter(|(judged, ..)| judged.unproven).count();
    let verdicts: Vec<CaseVerdict> = judged
        .into_iter()
        .map(|(judged, case)| CaseVerdict {
            float64_ulps: passed_ulps(&judged, policy, case),
            reference: case.reference.clone(),
            hash: judged.key,
            verdict: judged.verdict,
            provenance: judged.provenance,
            error_check: judged.error_check,
            snowflake_message: None,
            microsecond_receipt: None,
        })
        .collect();
    let verified = merge_provenance(
        verdicts
            .iter()
            .filter(|verdict| verdict.verdict == Verdict::Passed)
            .filter_map(|verdict| verdict.provenance.as_ref()),
    );
    Ok(VerifyReport {
        claims: claim_verdicts(claims, cases, &verdicts),
        verified,
        cases: verdicts,
        unreferenced_results,
        unproven_sessions,
        unexercised_families: Vec::new(),
    })
}

/// The widest float limit a passed case relied on beyond the policy's, if any.
fn passed_ulps(judged: &ReverseJudged, policy: &Policy, case: &LoadedCase) -> Option<u64> {
    match (&judged.verdict, &judged.provenance) {
        (Verdict::Passed, Some(provenance)) => relied_case_ulps(policy, provenance, case),
        _ => None,
    }
}
