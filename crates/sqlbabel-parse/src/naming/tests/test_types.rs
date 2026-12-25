use sqlbabel_syntax::Dialect;

/// One engine's recorded answers for every keyword it was asked about, bare and in a qualified name.
pub(crate) struct EngineFixtureTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: Dialect,
    /// The JSON `scripts/probe_relation_names.py` wrote from the engine.
    pub(crate) fixture: &'static str,
    /// How many of the words the engine refused as a bare name.
    pub(crate) expected_refused: usize,
    /// Words the engine takes as a name that SQLBabel's parser for the dialect refuses in one.
    pub(crate) expected_sqlbabel_refused: &'static [&'static str],
}

/// Whether one dialect's strict parser takes a statement.
pub(crate) type StrictReader = fn(&str) -> bool;
