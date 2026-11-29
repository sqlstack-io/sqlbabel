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

pub(crate) struct SourceSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) reference: &'static str,
    pub(crate) dialect: &'static str,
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
