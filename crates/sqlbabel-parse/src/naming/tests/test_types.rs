use sqlbabel_syntax::Dialect;

pub(crate) struct IdentifierTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: Dialect,
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_table: [&'static str; 2],
    pub(crate) expected_column: [&'static str; 2],
    pub(crate) expected_same_table: Option<bool>,
    pub(crate) expected_same_column: Option<bool>,
}

/// One engine's recorded answers for every keyword it was asked about, bare and in a qualified name.
pub(crate) struct EngineFixtureTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: Dialect,
    /// The JSON `scripts/probe_relation_names.py` wrote from the engine.
    pub(crate) fixture: &'static str,
    /// How many of the words the engine refused as a bare name.
    pub(crate) expected_refused: usize,
}

/// Whether one dialect's strict parser takes a statement.
pub(crate) type StrictReader = fn(&str) -> bool;
