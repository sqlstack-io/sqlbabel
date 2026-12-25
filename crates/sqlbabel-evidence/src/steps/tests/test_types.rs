use crate::steps::models::StepLowering;
use crate::steps::models::StepReceipt;

pub(crate) struct ProvenTestCase {
    pub(crate) description: &'static str,
    pub(crate) edited: fn(StepReceipt) -> StepReceipt,
    pub(crate) overwritten: &'static [(&'static str, &'static str)],
    pub(crate) expected_reason: &'static str,
}

pub(crate) struct StepProblemsTestCase {
    pub(crate) description: &'static str,
    pub(crate) files: &'static [(&'static str, &'static str)],
    pub(crate) expected_problems: Vec<&'static str>,
}

pub(crate) struct BoundLoweringTestCase {
    pub(crate) description: &'static str,
    pub(crate) lowering: fn(&str, &str) -> Option<StepLowering>,
    pub(crate) expected_problems: Vec<&'static str>,
}

pub(crate) struct SealedTestCase {
    pub(crate) description: &'static str,
    pub(crate) skipped: &'static [&'static str],
    pub(crate) engine: &'static str,
    pub(crate) mutations: &'static [&'static str],
    pub(crate) expected_reason: Option<&'static str>,
}

/// A guarded prover run: files replacing or adding to the complete guarded run's, and why sealing refuses it, if it does.
pub(crate) struct GuardedSealTestCase {
    pub(crate) description: &'static str,
    pub(crate) files: &'static [(&'static str, &'static str)],
    pub(crate) expected_reason: Option<&'static str>,
}

pub(crate) struct GuardOutcomeTestCase {
    pub(crate) description: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_guard: Option<&'static str>,
}

pub(crate) struct TypedProblemsTestCase {
    pub(crate) description: &'static str,
    pub(crate) classes:
        fn(&str, &str) -> Result<Option<Vec<crate::steps::models::StepClass>>, String>,
    pub(crate) files: Vec<(&'static str, &'static str)>,
    pub(crate) expected_problems: Vec<&'static str>,
}
