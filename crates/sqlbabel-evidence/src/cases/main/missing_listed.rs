//! `missing_listed`: the cases a policy's `expected_divergences` lists that the loaded cases lack.

use std::collections::BTreeSet;

use sqlbabel_policy::policy::models::Policy;

use crate::cases::models::LoadedCase;

/// A problem for each case `policy` lists under `expected_divergences` that `cases`, loaded from the whole cases root, do not hold.
pub fn missing_listed(policy: &Policy, cases: &[LoadedCase]) -> Vec<String> {
    let loaded: BTreeSet<&str> = cases.iter().map(|case| case.reference.as_str()).collect();
    policy
        .expected_divergences
        .keys()
        .filter(|reference| !loaded.contains(reference.as_str()))
        .map(|reference| {
            format!("expected_divergences: no case {reference} under the cases directory")
        })
        .collect()
}
