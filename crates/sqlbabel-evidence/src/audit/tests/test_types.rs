use std::path::Path;

/// What the stored and the fresh recording hold, and how the audit reads them.
pub(crate) struct AuditTestCase {
    pub(crate) description: &'static str,
    pub(crate) reverse_target: Option<&'static str>,
    pub(crate) stored: fn(&Path),
    pub(crate) fresh: fn(&Path),
    pub(crate) expected_outcome: &'static str,
    pub(crate) expected_detail: &'static str,
}

/// The stored and fresh recording of the listed case, the list, and what exempting makes of it: the rendered outcome's start, or part of the error.
pub(crate) struct ExemptTestCase {
    pub(crate) description: &'static str,
    pub(crate) stored: fn(&Path),
    pub(crate) fresh: fn(&Path),
    pub(crate) list: &'static str,
    pub(crate) expected_outcome: Result<&'static str, &'static str>,
}
