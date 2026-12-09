//! `verify_cases`: every case's verdict against its recorded result, and every claim's support.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rayon::iter::{IntoParallelRefIterator, ParallelIterator};

use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;

use crate::cases::models::{CaseRole, LoadedCase};
use crate::errors::EvidenceError;
use crate::results::main::recorded_hashes::recorded_hashes;
use crate::results::models::SessionDefaults;
use crate::verify::_helpers::judge::shown_type_claims;
use crate::verify::_helpers::judge::{judge, relied_float64_ulps};
use crate::verify::_helpers::messages::recorded_message;
use crate::verify::_helpers::replay_cache::replay_context;
use crate::verify::main::claim_verdicts::claim_verdicts;
use crate::verify::models::{
    CaseVerdict, ClaimSupport, ReplayCache, Verdict, VerifyInputs, VerifyReport,
};
use crate::verify::types::{CaseConverter, FailureModes};
use sqlbabel_policy::policy::models::Policy;

/// Replays recorded cases, checks equivalence pairs, and counts the passed cases behind claims.
pub fn verify_cases(inputs: VerifyInputs<'_>) -> Result<VerifyReport, EvidenceError> {
    let VerifyInputs {
        cases,
        results,
        policy,
        converter,
        claims,
        failure_modes,
        audit_results,
        session_defaults,
        replay_cache,
    } = inputs;
    let context = replay_cache.map(|cache| replay_context(&cache.scope, policy, failure_modes));
    let cache = replay_cache.zip(context.as_deref());
    let referenced: BTreeSet<&str> = cases.iter().map(|case| case.hash.as_str()).collect();
    let unreferenced_results: Vec<String> = recorded_hashes(results)?
        .into_iter()
        .filter(|hash| !referenced.contains(hash.as_str()))
        .collect();
    let judged: Vec<(CaseVerdict, bool, ClaimSupport)> = cases
        .par_iter()
        .filter(|case| !matches!(case.role, CaseRole::EquivalenceCanonical { .. }))
        .map(|case| {
            judged_case(
                case,
                (results, audit_results, session_defaults),
                (policy, cache),
                (converter, failure_modes),
            )
        })
        .collect::<Result<_, EvidenceError>>()?;
    let unproven_sessions: usize = judged.iter().filter(|(_, unproven, _)| *unproven).count();
    let forms = cases
        .iter()
        .filter(|case| !matches!(case.role, CaseRole::EquivalenceCanonical { .. }))
        .map(|case| case.construct.clone());
    let verdicts: Vec<CaseVerdict> = shown_type_claims(
        judged
            .into_iter()
            .zip(forms)
            .map(|((verdict, _, support), form)| (verdict, form, support))
            .collect(),
    );
    let verified = merge_provenance(
        verdicts
            .iter()
            .filter(|verdict| verdict.verdict == Verdict::Passed)
            .filter_map(|verdict| verdict.provenance.as_ref()),
    );
    let unexercised_families = unexercised_families(policy, cases, &verdicts);
    Ok(VerifyReport {
        claims: claim_verdicts(claims, cases, &verdicts),
        verified,
        cases: verdicts,
        unreferenced_results,
        unproven_sessions,
        unexercised_families,
    })
}

/// Each per-family float limit, as `divergence/family`, that no passed case of that family relies on.
fn unexercised_families(
    policy: &Policy,
    cases: &[LoadedCase],
    verdicts: &[CaseVerdict],
) -> Vec<String> {
    let family_of: BTreeMap<&str, &str> = cases
        .iter()
        .filter_map(|case| Some((case.reference.as_str(), case.family.as_deref()?)))
        .collect();
    let mut exercised: BTreeSet<(&str, &str)> = BTreeSet::new();
    for verdict in verdicts {
        let (Verdict::Passed, Some(family), Some(provenance)) = (
            &verdict.verdict,
            family_of.get(verdict.reference.as_str()),
            verdict.provenance.as_ref(),
        ) else {
            continue;
        };
        for id in provenance.column_divergences.keys() {
            exercised.insert((id.as_str(), *family));
        }
    }
    let named: BTreeSet<&str> = family_of.values().copied().collect();
    let mut unexercised: Vec<String> = Vec::new();
    for (id, divergence) in &policy.divergences {
        let families = &divergence.float64_family_ulps;
        if !families
            .keys()
            .any(|family| named.contains(family.as_str()))
        {
            continue;
        }
        for family in families.keys() {
            if !exercised.contains(&(id.as_str(), family.as_str())) {
                unexercised.push(format!("{id}/{family}"));
            }
        }
    }
    unexercised
}

/// One case's verdict with Snowflake's message, whether its result's session is unproven, and what it shows of its claimed types.
fn judged_case(
    case: &LoadedCase,
    (results, audit_results, session_defaults): (&Path, Option<&Path>, Option<&SessionDefaults>),
    (policy, cache): (&Policy, Option<(&ReplayCache, &str)>),
    checks: (&dyn CaseConverter, &FailureModes),
) -> Result<(CaseVerdict, bool, ClaimSupport), EvidenceError> {
    let mut support = ClaimSupport::default();
    let ((verdict, provenance, error_check), unproven, microsecond_receipt) = judge(
        (case, &mut support),
        (results, session_defaults),
        (policy, cache),
        checks,
    );
    let snowflake_message = match error_check {
        Some(_) => recorded_message(&case.hash, results, audit_results)?,
        None => None,
    };
    let float64_ulps = match (&verdict, &provenance) {
        (Verdict::Passed, Some(provenance)) => {
            Some(relied_float64_ulps(policy, provenance, case)).filter(|ulps| *ulps > 0)
        }
        _ => None,
    };
    let verdict = CaseVerdict {
        reference: case.reference.clone(),
        hash: case.hash.clone(),
        verdict,
        provenance,
        error_check,
        snowflake_message,
        float64_ulps,
        microsecond_receipt,
    };
    Ok((verdict, unproven, support))
}
