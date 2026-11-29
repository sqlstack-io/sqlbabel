use crate::sqlite::conversion::models::StorageClass;

/// A query after its `WITH` fixture, the DuckDB SQL it must convert to, and the result columns' classes.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) fixture: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_select: &'static str,
    pub(crate) expected_classes: &'static [StorageClass],
}

/// A query over the fixture and the divergences its conversion relies on, each with its constructs.
pub(crate) struct DivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_divergences: &'static [(&'static str, &'static [&'static str])],
}

/// A statement conversion refuses, written after its `WITH` fixture, and the construct its refusal names.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) fixture: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_construct: &'static str,
}
