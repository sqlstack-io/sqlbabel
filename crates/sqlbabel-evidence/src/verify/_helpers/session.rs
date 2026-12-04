//! Whether a result was recorded under the session parameters its case's profile sets and pins.

use sqlbabel_policy::policy::models::SessionValue;

use crate::cases::models::LoadedCase;
use crate::constants::{TIME_ZONE_PARAMETER, UTC_ZONE_NAMES};
use crate::results::models::{ResultMetadata, SessionDefaults};

/// How a result's recorded session compares with its profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SessionCheck {
    /// Every set and pinned parameter had the profile's value.
    Matches,
    /// Recorded before pinning, and no account defaults are recorded to vouch for it.
    Unproven,
    /// A parameter had another value.
    Mismatch(String),
}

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

/// `checked` unless the profile names fixture-schema defaults: only the recorded session defaults prove them, as no result reports its schema's.
fn fixture_schema(
    case: &LoadedCase,
    defaults: Option<&SessionDefaults>,
    checked: SessionCheck,
) -> SessionCheck {
    if case.fixture_schema.is_empty() || matches!(checked, SessionCheck::Mismatch(_)) {
        return checked;
    }
    let Some(defaults) = defaults else {
        return SessionCheck::Unproven;
    };
    for (key, value) in &case.fixture_schema {
        let recorded = defaults.fixture_schema.get(key);
        if !recorded.is_some_and(|recorded| same(recorded, value)) {
            return SessionCheck::Mismatch(format!(
                "the recorded defaults give the fixture schema's {key} as {}, not {}",
                recorded.map_or("unrecorded", String::as_str),
                value.text()
            ));
        }
    }
    checked
}

/// How the recorded session compares with the profile's set and pinned parameters.
fn recorded_session(
    case: &LoadedCase,
    metadata: &ResultMetadata,
    defaults: Option<&SessionDefaults>,
) -> SessionCheck {
    if let Some(effective) = &metadata.effective_parameters {
        let expected = case
            .session_parameters
            .iter()
            .chain(&case.pinned_parameters);
        for (key, value) in expected {
            let actual = effective.get(key).cloned().flatten();
            if !actual.as_deref().is_some_and(|actual| same(actual, value)) {
                return SessionCheck::Mismatch(format!(
                    "session parameter {key} was recorded as {}, but the profile sets {}",
                    actual.as_deref().unwrap_or("nothing"),
                    value.text()
                ));
            }
        }
        return SessionCheck::Matches;
    }
    if case.pinned_parameters.is_empty() {
        return SessionCheck::Matches;
    }
    let Some(defaults) = defaults else {
        return SessionCheck::Unproven;
    };
    for (key, value) in &case.pinned_parameters {
        let default = defaults.parameters.get(key);
        if !default.is_some_and(|default| same(default, value)) {
            return SessionCheck::Mismatch(format!(
                "recorded before {key} was pinned, and the account default is {}, not {}",
                default.map_or("unrecorded", String::as_str),
                value.text()
            ));
        }
    }
    SessionCheck::Matches
}

/// `checked` for a case without a clock bound. A clock case fails unless its session is proven and its profile sets or pins the source engine's zone to UTC, the only zone its readings bound values in.
fn clock_session(case: &LoadedCase, checked: SessionCheck) -> SessionCheck {
    if case.clock.is_none() {
        return checked;
    }
    let utc = case
        .session_parameters
        .iter()
        .chain(&case.pinned_parameters)
        .any(|(key, value)| {
            key.eq_ignore_ascii_case(TIME_ZONE_PARAMETER) && utc_zone(value.text().trim())
        });
    match checked {
        SessionCheck::Unproven => SessionCheck::Mismatch(
            "the clock case's recorded session is unproven, so its zone is unknown".to_owned(),
        ),
        SessionCheck::Matches if !utc => SessionCheck::Mismatch(
            "the clock case's profile pins no UTC zone, so its readings bound none of its values"
                .to_owned(),
        ),
        checked => checked,
    }
}

/// Whether a reported value is the profile's, ignoring case and surrounding space; every UTC zone name is one value.
fn same(actual: &str, value: &SessionValue) -> bool {
    let expected = value.text();
    let (actual, expected) = (actual.trim(), expected.trim());
    actual.eq_ignore_ascii_case(expected) || (utc_zone(actual) && utc_zone(expected))
}

/// Whether `name` is one of the UTC zone's names.
fn utc_zone(name: &str) -> bool {
    UTC_ZONE_NAMES
        .iter()
        .any(|utc| utc.eq_ignore_ascii_case(name))
}
