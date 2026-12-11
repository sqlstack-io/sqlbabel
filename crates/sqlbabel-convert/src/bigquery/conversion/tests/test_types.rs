/// A query after the shared fixture and a part of the DuckDB SQL it must convert to.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_select: &'static str,
}

/// A query after the shared fixture that conversion refuses, the construct its refusal names, and a part of its reason.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_construct: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A query after the shared fixture and the result columns, by position, that rely on a divergence once converted.
pub(crate) struct ColumnDivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_columns: &'static [usize],
}
