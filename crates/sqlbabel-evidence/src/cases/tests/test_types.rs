pub(crate) struct UtilityQueryTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: Option<&'static str>,
}

pub(crate) struct HashTestCase {
    pub(crate) description: &'static str,
    pub(crate) replace: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_same_hash: bool,
}

/// A case of the test file, by its position, and the hash it had before effect cases existed.
pub(crate) struct GoldenHashTestCase {
    pub(crate) description: &'static str,
    pub(crate) index: usize,
    pub(crate) expected_hash: &'static str,
}

/// A load under a policy naming `dialect`, and the problem it reports, if any.
pub(crate) struct DialectLoadTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: &'static str,
    pub(crate) replace: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_problem: Option<&'static str>,
}

pub(crate) struct LoadTestCase {
    pub(crate) description: &'static str,
    pub(crate) replace: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_problem: Option<&'static str>,
}

/// An effect case's variant and the statements and probe queries the recorder gets for its effect case, or a fragment of why they cannot be written.
pub(crate) struct PendingProbeTestCase {
    pub(crate) description: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_effect:
        Result<(&'static [&'static str], &'static [&'static str]), &'static str>,
}

pub(crate) struct SourceSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) reference: &'static str,
    pub(crate) dialect: &'static str,
    pub(crate) expected_sql: &'static str,
}

pub(crate) struct WithExpansionTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
}

pub(crate) struct RowOrdinalTestCase {
    pub(crate) description: &'static str,
    pub(crate) row: usize,
    pub(crate) expected_ordinal: Option<usize>,
}

pub(crate) struct RowSourceTestCase {
    pub(crate) description: &'static str,
    pub(crate) reference: &'static str,
    pub(crate) replace: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_rows: Option<usize>,
}

/// A load under a policy listing cases under `expected_divergences`, the divergence the sorted case expects, and the problem, if any.
pub(crate) struct ListedDivergenceTestCase {
    pub(crate) description: &'static str,
    /// The policy's `[expected_divergences]` table, or nothing.
    pub(crate) listed: &'static str,
    pub(crate) replace: &'static str,
    pub(crate) with: &'static str,
    pub(crate) expected_divergence: Option<&'static str>,
    pub(crate) expected_problem: Option<&'static str>,
}

/// A generated translation file beside its hand-written sibling, if any, and the load problem they give, if any.
pub(crate) struct HandSiblingTestCase {
    pub(crate) description: &'static str,
    /// Each file's name under `cases/translation/` and its text.
    pub(crate) files: Vec<(&'static str, String)>,
    pub(crate) expected_problem: Option<&'static str>,
}
