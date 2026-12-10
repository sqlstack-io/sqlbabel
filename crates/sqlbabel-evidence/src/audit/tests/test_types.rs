use std::path::Path;

use crate::audit::models::AuditOutcome;

/// What the stored and the fresh recording hold, and how the audit reads them.
pub(crate) struct AuditTestCase {
    pub(crate) description: &'static str,
    pub(crate) stored: fn(&Path),
    pub(crate) fresh: fn(&Path),
    pub(crate) expected_outcome: &'static str,
    pub(crate) expected_detail: &'static str,
}

/// The audited case's outcome, the list, and what exempting makes of it.
pub(crate) struct ExemptTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcome: AuditOutcome,
    pub(crate) list: &'static str,
    pub(crate) expected_outcome: Result<&'static str, &'static str>,
}
