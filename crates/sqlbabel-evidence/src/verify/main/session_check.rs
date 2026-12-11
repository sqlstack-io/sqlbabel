//! `session_check`: whether a result was recorded under the session parameters its case's profile sets and pins.

use crate::cases::models::LoadedCase;
use crate::results::models::{ResultMetadata, SessionDefaults};
use crate::verify::_helpers::session::{clock_session, fixture_schema, recorded_session};
use crate::verify::models::SessionCheck;

/// Effective values when the result has them; the recorded account defaults otherwise. A clock case also needs a proven session in UTC.
pub(crate) fn session_check(
    case: &LoadedCase,
    metadata: &ResultMetadata,
    defaults: Option<&SessionDefaults>,
) -> SessionCheck {
    clock_session(
        case,
        fixture_schema(case, defaults, recorded_session(case, metadata, defaults)),
    )
}
