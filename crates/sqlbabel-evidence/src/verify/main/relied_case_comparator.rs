//! `relied_case_comparator`: the comparator a conversion's relied divergences widen, for the arms that judge another engine's recording.

use std::borrow::Cow;

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{ComparatorPolicy, Policy};

use crate::cases::models::LoadedCase;
use crate::verify::_helpers::judge::relied_comparator;

/// The policy's comparator for `case`, widening 64-bit float columns only where its relied divergences allow it.
pub(crate) fn relied_case_comparator<'policy>(
    policy: &'policy Policy,
    provenance: &Provenance,
    case: &LoadedCase,
) -> Cow<'policy, ComparatorPolicy> {
    relied_comparator(policy, provenance, case.family.as_deref())
}
