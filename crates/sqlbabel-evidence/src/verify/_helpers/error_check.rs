//! How DuckDB's error compares with the recorded warehouse error.

use sqlbabel_diagnostics::failures::constants::{RAISE_ID_MARKER, USER_RAISED_PREFIX};
use sqlbabel_diagnostics::failures::main::engine_failure::engine_failure;
use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_diagnostics::snowflake::failures::main::snowflake_kind::snowflake_kind;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};

use crate::dialects::main::evidence_profile::evidence_profile;
use crate::results::models::RecordedFailure;
use crate::verify::models::ErrorCheck;
use crate::verify::types::FailureModes;

/// Compare error kinds, requiring the full message for BigQuery ERROR because it has no distinct code.
pub(crate) fn error_check(
    (recorded, error): (&RecordedFailure, &str),
    provenance: &Provenance,
    (policy, failure_modes): (&Policy, &FailureModes),
) -> ErrorCheck {
    let profile_kind = match evidence_profile(policy.source_dialect) {
        Ok(profile) => profile.failure_kind(recorded),
        Err(_) => return unknown(recorded),
    };
    let (kind, codes) = match profile_kind {
        _ if policy.source_dialect == EvidenceDialect::Bigquery
            && recorded.sqlstate.as_deref() == Some("invalidQuery")
            && let Some(message) = error.strip_prefix(USER_RAISED_PREFIX)
            && recorded.message.as_deref() == Some(message) =>
        {
            (ErrorKind::UserRaised, None)
        }
        Some(Some(kind)) => (kind, None),
        Some(None) => return unknown(recorded),
        None => {
            let (Some(errno), Some(sqlstate)) = (recorded.errno, recorded.sqlstate.as_deref())
            else {
                return unknown(recorded);
            };
            let Some(kind) = snowflake_kind(errno, sqlstate) else {
                return unknown(recorded);
            };
            (kind, Some((errno, sqlstate)))
        }
    };
    if !(policy.source_dialect == EvidenceDialect::Bigquery
        && error.starts_with(USER_RAISED_PREFIX))
        && let Some(divergence) = policy.divergences.keys().find(|divergence| {
            error.contains(&format!("{divergence}:"))
                || error.contains(&format!("{divergence}{RAISE_ID_MARKER}"))
        })
    {
        return ErrorCheck::DivergenceRaise {
            divergence: divergence.clone(),
        };
    }
    let duckdb = engine_failure(error);
    if let (Some(tagged), Some((errno, _))) = (duckdb.and_then(|failure| failure.snowflake), codes)
        && tagged.errno != errno
    {
        return ErrorCheck::ErrnoMismatch {
            recorded: errno,
            tagged: tagged.errno,
        };
    }
    if duckdb.map(|failure| failure.kind) != Some(kind) {
        return ErrorCheck::KindMismatch {
            snowflake: kind,
            duckdb: duckdb.map(|failure| failure.kind),
            error: error.to_owned(),
        };
    }
    let declared = provenance
        .rules
        .iter()
        .filter_map(|rule| failure_modes.get(rule))
        .flatten()
        .any(|mode| declares(mode, kind, codes));
    match declared {
        true => ErrorCheck::Agrees { kind },
        false => ErrorCheck::Undeclared {
            errno: recorded.errno,
            sqlstate: recorded.sqlstate.clone().unwrap_or_default(),
        },
    }
}

fn unknown(recorded: &RecordedFailure) -> ErrorCheck {
    ErrorCheck::UnknownSnowflakeError {
        errno: recorded.errno,
        sqlstate: recorded.sqlstate.clone(),
    }
}

/// Whether `mode` declares the error: by kind and Snowflake code, or by kind for a warehouse without codes.
fn declares(mode: &FailureMode, kind: ErrorKind, codes: Option<(i64, &str)>) -> bool {
    mode.kind == kind
        && match codes {
            Some((errno, sqlstate)) => mode
                .snowflake
                .iter()
                .any(|code| code.errno == errno && code.sqlstate == sqlstate),
            None => mode.snowflake.is_empty(),
        }
}
