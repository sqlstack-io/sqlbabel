//! Audit outcomes.

use serde::{Deserialize, Serialize};

/// One re-recorded case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    /// The case hash.
    pub hash: String,
    /// `<file>#<id>`, when a current case names the hash.
    pub reference: Option<String>,
    /// The warehouse version of the stored result.
    pub stored_warehouse_version: Option<String>,
    /// The warehouse version of the fresh result.
    pub fresh_warehouse_version: Option<String>,
    /// The comparison.
    #[serde(flatten)]
    pub outcome: AuditOutcome,
}

/// How a fresh recording compares with the stored one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AuditOutcome {
    /// Identical results.
    Matched,
    /// Different results; with equal warehouse versions this suggests the stored result was altered.
    Differed {
        /// The first difference.
        detail: String,
    },
    /// A case a list names as changing between recordings, such as one reading the clock, whose result is otherwise identical; never counted as matched.
    Exempt {
        /// Why the list names the case.
        reason: String,
        /// The first difference, or that this recording matched.
        detail: String,
    },
    /// A result could not be read.
    Invalid {
        /// Why.
        detail: String,
    },
}

/// A case whose result changes between recordings, such as one reading the clock.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NondeterministicCase {
    /// `<file>#<id>`.
    pub reference: String,
    /// Why its result changes.
    pub reason: String,
    /// The result columns whose values change; every other part of the result compares exactly.
    pub columns: Vec<String>,
}

/// A list of nondeterministic cases, as `[[case]]` tables.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NondeterministicList {
    /// The cases.
    pub case: Vec<NondeterministicCase>,
}
