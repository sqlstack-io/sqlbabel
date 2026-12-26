use sqlbabel_evidence::verify::models::ErrorCheck;
use sqlbabel_policy::policy::models::EvidenceDialect;

pub(crate) struct MarkerTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_converted: bool,
}

pub(crate) struct UnicodeSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) value: &'static str,
    pub(crate) expected_failures: Vec<String>,
}

pub(crate) struct ErrorNoteTestCase {
    pub(crate) description: &'static str,
    pub(crate) check: ErrorCheck,
    /// The engine that recorded the case.
    pub(crate) dialect: &'static str,
    pub(crate) expected_note: &'static str,
}

pub(crate) struct RecordingEngineTestCase {
    pub(crate) description: &'static str,
    /// The policy's source dialect.
    pub(crate) dialect: EvidenceDialect,
    pub(crate) expected_engine: &'static str,
}
