use std::path::Path;

use crate::check::models::LocalVerdict;
use crate::report::models::{ReceiptDisagreements, Snapshot, SnapshotDiff};

/// A change from the base snapshot, the diff it must produce, and whether that diff fails.
pub(crate) struct DiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: fn(Snapshot) -> Snapshot,
    pub(crate) expected_diff: SnapshotDiff,
    pub(crate) fails: bool,
}

/// A change to both snapshots, and the diff it must produce.
pub(crate) struct BaseDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: fn(Snapshot) -> Snapshot,
    pub(crate) head: fn(Snapshot) -> Snapshot,
    pub(crate) expected_diff: SnapshotDiff,
}

/// Receipts and expectations set by `mutate`, a base and a head parser, and what the diff must flag.
pub(crate) struct ParserChangeTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    pub(crate) base: fn(&str) -> LocalVerdict,
    pub(crate) head: fn(&str) -> LocalVerdict,
    pub(crate) expected_parsed_cases_refused: Vec<&'static str>,
    pub(crate) expected_syntax_error_cases_accepted: Vec<&'static str>,
    pub(crate) expected_documented_cases_accepted: Vec<&'static str>,
}

/// Claims set on both snapshots, the disagreements listed now and on the target branch, and the diff.
pub(crate) struct DisagreementTestCase {
    pub(crate) description: &'static str,
    pub(crate) both: fn(Snapshot) -> Snapshot,
    pub(crate) listed: fn() -> ReceiptDisagreements,
    pub(crate) target: fn() -> ReceiptDisagreements,
    pub(crate) expected_diff: SnapshotDiff,
}

/// A head parser on a documented syntax-error case, and whether the gate must fail.
pub(crate) struct GateTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: fn(&str) -> LocalVerdict,
    pub(crate) expected_unlisted_syntax_errors_accepted: Vec<&'static str>,
    pub(crate) expected_fails: bool,
}

/// A change to the verified tree, and the counts the summary must report.
pub(crate) struct SummarizeTestCase {
    pub(crate) description: &'static str,
    pub(crate) mutate: fn(&Path),
    pub(crate) expected_forms: usize,
    pub(crate) expected_verified: usize,
    pub(crate) expected_absent_forms: usize,
}

/// Suppress rows appended to `limits.toml`, and how many the summary reports.
pub(crate) struct SuppressionTestCase {
    pub(crate) description: &'static str,
    pub(crate) suppressions: &'static str,
    pub(crate) expected_suppressed: usize,
    pub(crate) expected_query_suppressed: usize,
}

/// A head and target baseline, the reasons listed for removed cases, and the removals that fail.
pub(crate) struct RemovedCaseTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: fn(Snapshot) -> Snapshot,
    pub(crate) target: fn(Snapshot) -> Snapshot,
    pub(crate) listed: fn() -> ReceiptDisagreements,
    pub(crate) expected_removed: Vec<&'static str>,
}

/// A head whose committed baseline was re-recorded to match it, the reasons listed, and the
/// forms and obligations the diff must then name as lost against the target branch's baseline.
pub(crate) struct TargetLossTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: fn(Snapshot) -> Snapshot,
    pub(crate) listed: fn() -> ReceiptDisagreements,
    pub(crate) expected_forms: Vec<&'static str>,
    pub(crate) expected_obligations: Vec<&'static str>,
}

/// A committed baseline, and the fields the diff must then name as missing.
pub(crate) struct BaselineFieldTestCase {
    pub(crate) description: &'static str,
    pub(crate) committed: fn(Snapshot) -> Snapshot,
    pub(crate) expected_missing: Vec<&'static str>,
}

/// Adopted former orphans on the head, the target baseline, and the ids the diff must call unproven.
pub(crate) struct FormerOrphanTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: fn(Snapshot) -> Snapshot,
    pub(crate) target: fn(Snapshot) -> Snapshot,
    pub(crate) expected_unproven: Vec<&'static str>,
}
