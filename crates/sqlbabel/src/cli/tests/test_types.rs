use sqlbabel_evidence::verify::models::ErrorCheck;

pub(crate) struct ErrorNoteTestCase {
    pub(crate) description: &'static str,
    pub(crate) check: ErrorCheck,
    /// The engine that recorded the case.
    pub(crate) dialect: &'static str,
    pub(crate) expected_note: &'static str,
}
