//! `case_comparator`: the comparison rules for a conversion and its case family.

use std::borrow::Cow;

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{ComparatorPolicy, Policy};

use crate::cases::models::LoadedCase;
use crate::verify::_helpers::judge::relied_comparator;

/// Reverse replay uses the same column and family limits as forward replay.
pub(crate) fn case_comparator<'policy>(
    policy: &'policy Policy,
    provenance: &Provenance,
    case: &LoadedCase,
) -> Cow<'policy, ComparatorPolicy> {
    relied_comparator(policy, provenance, case.family.as_deref())
}
