//! `verify_reverse_cases`: every DuckDB case's verdict, DuckDB's rows for its source SQL judged against the target's recording of its conversion.

use std::collections::BTreeSet;

use rayon::iter::{IntoParallelRefIterator, ParallelIterator};

use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;

use crate::audit::constants::EFFECT_RECEIPT_SUFFIX;
use crate::cases::models::CaseRole;
use crate::errors::EvidenceError;
use crate::results::main::recorded_hashes::recorded_hashes;
use crate::reverse::_helpers::reverse_judge::reverse_judge;
use crate::reverse::types::ReverseTarget;
use crate::verify::main::case_comparator::case_comparator;
use crate::verify::main::claim_verdicts::claim_verdicts;
use crate::verify::models::{CaseVerdict, Verdict, VerifyInputs, VerifyReport};

/// Replays each case's DuckDB source and compares the target's recording of its conversion; the replay cache, audit results and failure modes are not read.
pub fn verify_reverse_cases(
    target: &dyn ReverseTarget,
    inputs: VerifyInputs<'_>,
) -> Result<VerifyReport, EvidenceError> {
    let VerifyInputs {
        cases,
        results,
        policy,
        converter,
        claims,
        session_defaults,
        ..
    } = inputs;
    let judged: Vec<_> = cases
        .par_iter()
        .filter(|case| !matches!(case.role, CaseRole::EquivalenceCanonical { .. }))
        .map(|case| {
            let judged = reverse_judge(
                (target, policy),
                case,
                (results, session_defaults),
                converter,
            );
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
            reference: case.reference.clone(),
            hash: judged.key,
            float64_ulps: match (&judged.verdict, &judged.provenance) {
                (Verdict::Passed, Some(provenance)) => case_comparator(policy, provenance, case)
                    .float64_column_ulps
                    .values()
                    .copied()
                    .max(),
                _ => None,
            },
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
