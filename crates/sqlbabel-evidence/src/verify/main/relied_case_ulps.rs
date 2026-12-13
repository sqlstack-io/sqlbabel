//! `relied_case_ulps`: the float limit a conversion's relied divergences allow, for the arms that judge another engine's recording.

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::Policy;

use crate::cases::models::LoadedCase;
use crate::verify::_helpers::judge::relied_float64_ulps;

/// The most units in the last place a result column of `case` may differ by beyond the policy's limit, where any.
pub(crate) fn relied_case_ulps(
    policy: &Policy,
    provenance: &Provenance,
    case: &LoadedCase,
) -> Option<u64> {
    let ulps = relied_float64_ulps(policy, provenance, case);
    (ulps > 0).then_some(ulps)
}
