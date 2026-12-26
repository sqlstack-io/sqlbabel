//! The cases the pattern readers' tests run.

/// An operator whose recorded PostgreSQL 17 answers the reader must reproduce, and the patterns PostgreSQL reads that the reader refuses for it.
pub(crate) struct RecordedOperatorTestCase {
    pub(crate) description: &'static str,
    pub(crate) operator: &'static str,
    pub(crate) expected_unsupported: &'static [&'static str],
}
