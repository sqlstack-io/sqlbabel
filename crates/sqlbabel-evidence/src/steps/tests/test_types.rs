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
    pub(crate) lowering: fn(&str, &str) -> Option<String>,
    pub(crate) expected_problems: Vec<&'static str>,
}
