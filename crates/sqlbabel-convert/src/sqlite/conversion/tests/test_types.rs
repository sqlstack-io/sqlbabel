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

/// An effect case's SQLite setup and statements, and the DuckDB statements they convert to, or the refusal text that stops them.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_statements: &'static [&'static str],
    /// Empty when the case converts.
    pub(crate) expected_refusal: &'static str,
}

/// A statement and the values bound to its markers, the DuckDB SQL and typed values it converts to, and its result columns' classes; or, when `expected_refusal` is set, the refusal text that stops it.
pub(crate) struct ParameterTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) bindings: &'static [(&'static str, &'static str)],
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_values: &'static [&'static str],
    pub(crate) expected_classes: &'static [StorageClass],
    /// Empty when the statement converts.
    pub(crate) expected_refusal: &'static str,
}
