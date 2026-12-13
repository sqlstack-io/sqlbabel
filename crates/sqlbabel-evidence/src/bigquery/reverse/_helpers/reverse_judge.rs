//! One DuckDB case judged: DuckDB's rows for its source SQL against BigQuery's recording of its conversion.

use std::path::Path;

use sqlbabel_compare::comparison::main::compare_with_members::compare_with_members;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_diagnostics::failures::main::engine_failure::engine_failure;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{DivergenceFailure, EvidenceDialect, Policy};

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::reverse::_helpers::effect_judge::reverse_effect_judge;
use crate::bigquery::reverse::_helpers::reverse_result_key::reverse_result_key;
use crate::bigquery::reverse::_helpers::source_members::source_members;
use crate::bigquery::reverse::constants::{SETUP_UNRECORDED, STATEMENT_CONSTRUCT, UNREPLAYED_CASE};
use crate::cases::models::{CaseRole, LoadedCase};
use crate::dialects::types::EvidenceProfile;
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::models::ReplaySettings;
use crate::results::main::load_result::load_result;
use crate::results::models::{RecordedOutcome, SessionDefaults, StoredResult};
use crate::verify::main::relied_case_comparator::relied_case_comparator;
use crate::verify::main::divergence_error::divergence_error;
use crate::verify::main::session_check::session_check;
use crate::verify::models::SessionCheck;
use crate::verify::models::{Conversion, ErrorCheck, Verdict};
use crate::verify::types::CaseConverter;

/// A reverse case's verdict, what its conversion relied on, how the two errors compare, its recording key, and whether its session is unproven.
pub(crate) struct ReverseJudged {
    /// The verdict.
    pub verdict: Verdict,
    /// What the conversion relied on, for a converted case.
    pub provenance: Option<Provenance>,
    /// How DuckDB's error compares with BigQuery's, where both raised.
    pub error_check: Option<ErrorCheck>,
    /// The recording key, or the case hash when nothing converted.
    pub key: String,
    /// Whether the recording's session is unproven.
    pub unproven: bool,
}

/// The verdict of `case`, its BigQuery recording read from `results`.
pub(crate) fn reverse_judge(
    case: &LoadedCase,
    (results, defaults): (&Path, Option<&SessionDefaults>),
    policy: &Policy,
    converter: &dyn CaseConverter,
) -> ReverseJudged {
    let refused = |reasons: Vec<String>, constructs: Vec<String>| ReverseJudged {
        verdict: Verdict::Refused {
            reasons,
            constructs,
            snowflake_rejected: false,
        },
        provenance: None,
        error_check: None,
        key: case.hash.clone(),
        unproven: false,
    };
    if case.effect.is_some() {
        return reverse_effect_judge(case, (results, defaults), policy, converter);
    }
    if !replayable(case) {
        return refused(
            vec![UNREPLAYED_CASE.to_owned()],
            vec![STATEMENT_CONSTRUCT.to_owned()],
        );
    }
    let (sql, provenance) = match converter.convert(case) {
        Conversion::Converted { setup, .. } if !setup.is_empty() => {
            return refused(
                vec![SETUP_UNRECORDED.to_owned()],
                vec![STATEMENT_CONSTRUCT.to_owned()],
            );
        }
        Conversion::Converted {
            sql, provenance, ..
        } => (sql, *provenance),
        Conversion::Refused {
            reasons,
            constructs,
        } => return refused(reasons, constructs),
    };
    let key = reverse_result_key(&case.reference, &sql);
    let judged =
        |verdict: Verdict, error_check: Option<ErrorCheck>, unproven: bool| ReverseJudged {
            verdict,
            provenance: Some(provenance.clone()),
            error_check,
            key: key.clone(),
            unproven,
        };
    let stored = match load_result(results, &key) {
        Ok(Some(stored)) => stored,
        Ok(None) => return judged(Verdict::Pending, None, false),
        Err(error) => {
            let reason = error.to_string();
            return judged(Verdict::Failed { reason }, None, false);
        }
    };
    let unproven = match session_check(case, &stored.metadata, defaults) {
        SessionCheck::Mismatch(reason) => return judged(Verdict::Failed { reason }, None, false),
        SessionCheck::Matches => false,
        SessionCheck::Unproven => true,
    };
    let (verdict, error_check) = recorded_verdict(case, &stored, policy, (&sql, &provenance));
    judged(verdict, error_check, unproven)
}

/// Whether the reverse arm replays `case`: one query with no setup, effect, clock, functions or equivalence role.
fn replayable(case: &LoadedCase) -> bool {
    case.role == CaseRole::Conversion
        && case.effect.is_none()
        && case.clock.is_none()
        && case.setup.is_empty()
        && case.setup_sql.is_empty()
        && case.bindings.is_empty()
        && case.values
}

/// The verdict of a converted case whose BigQuery recording is `stored`.
fn recorded_verdict(
    case: &LoadedCase,
    stored: &StoredResult,
    policy: &Policy,
    conversion: (&str, &Provenance),
) -> (Verdict, Option<ErrorCheck>) {
    if stored.metadata.source_dialect != EvidenceDialect::Bigquery {
        let reason = format!(
            "the recording is {}'s, not BigQuery's",
            stored.metadata.source_dialect.title()
        );
        return (Verdict::Failed { reason }, None);
    }
    if let Some(why) = stored
        .metadata
        .error
        .as_ref()
        .and_then(|error| error.environment.as_deref())
    {
        let reason = format!("the recording answers its environment, not the case: {why}");
        return (Verdict::Unproven { reason }, None);
    }
    if !matches!(
        stored.metadata.outcome,
        RecordedOutcome::Rows | RecordedOutcome::Error
    ) {
        let reason =
            "the recording holds no rows and no error, which only a query recording may not"
                .to_owned();
        return (Verdict::Failed { reason }, None);
    }
    let settings = ReplaySettings {
        time_zone: policy
            .session_profiles
            .get(&case.session_profile)
            .map_or_else(String::new, |profile| profile.duckdb_time_zone.clone()),
        null_order: policy.comparator.null_order.duckdb_setting().to_owned(),
    };
    let replayed = replay_on_engine((&[], &case.source_sql), None, &settings);
    let bigquery_message = stored
        .metadata
        .error
        .as_ref()
        .and_then(|error| error.message.clone())
        .unwrap_or_default();
    let comparator = relied_case_comparator(policy, conversion.1, case);
    match (&stored.rows, replayed) {
        (Some(recorded), Ok(rows)) if relies_on_members(policy, conversion.1) => {
            let groups = source_members(&case.source_sql)
                .and_then(|sql| replay_on_engine((&[], &sql), None, &settings));
            let verdict = match groups {
                Ok(groups) => match compare_with_members(
                    (recorded, &rows, &groups),
                    case.order,
                    &comparator,
                ) {
                    Ok(()) if case.expected_divergence.is_some() => Verdict::Failed {
                        reason: "the case expects a divergence, but BigQuery matched DuckDB"
                            .to_owned(),
                    },
                    Ok(()) => Verdict::Passed,
                    Err(mismatch) => Verdict::Failed {
                        reason: mismatch.to_string(),
                    },
                },
                Err(error) => Verdict::Failed {
                    reason: format!("the values each group holds could not be read: {error}"),
                },
            };
            (verdict, None)
        }
        (Some(recorded), Ok(rows)) => {
            match compare_with_replay(recorded, &rows, case.order, &comparator) {
                Ok(()) if case.expected_divergence.is_some() => {
                    let reason =
                        "the case expects a divergence, but BigQuery matched DuckDB".to_owned();
                    (Verdict::Failed { reason }, None)
                }
                Ok(()) => (Verdict::Passed, None),
                Err(mismatch) => {
                    let reason = mismatch.to_string();
                    (Verdict::Failed { reason }, None)
                }
            }
        }
        (Some(_), Err(error)) => {
            let reason = format!(
                "DuckDB raised, but BigQuery returned rows: {}",
                error.lines().next().unwrap_or_default()
            );
            (Verdict::Failed { reason }, None)
        }
        (None, Ok(_)) => (diverged(case, &bigquery_message, policy, conversion), None),
        (None, Err(error)) => {
            let check = match error_kinds(stored, &error) {
                ErrorCheck::Agrees { kind } => ErrorCheck::Agrees { kind },
                differs => {
                    divergence_raise(&bigquery_message, policy, conversion.1).unwrap_or(differs)
                }
            };
            (Verdict::Passed, Some(check))
        }
    }
}

/// Whether the conversion relies on a divergence returning any one of a group's values, so a picked column may hold any of them in either engine.
fn relies_on_members(policy: &Policy, provenance: &Provenance) -> bool {
    provenance.divergences.keys().any(|id| {
        policy
            .divergences
            .get(id)
            .is_some_and(|divergence| divergence.failure == DivergenceFailure::Member)
    })
}

/// Where both engines raised errors of different kinds: a divergence the conversion relied on whose declared error BigQuery raised, as the Snowflake arm counts its guards' raises.
fn divergence_raise(
    bigquery_message: &str,
    policy: &Policy,
    provenance: &Provenance,
) -> Option<ErrorCheck> {
    provenance
        .divergences
        .keys()
        .find(|id| divergence_error(bigquery_message, id, policy).is_some())
        .map(|id| ErrorCheck::DivergenceRaise {
            divergence: id.clone(),
        })
}

/// Where BigQuery raised and DuckDB returned rows: a divergence the conversion relied on whose error BigQuery raised, or a failure. The conversion's own `ERROR(...)` guard raising fails unless the case expects the divergence that guard declares.
fn diverged(
    case: &LoadedCase,
    bigquery_message: &str,
    policy: &Policy,
    (sql, provenance): (&str, &Provenance),
) -> Verdict {
    let first_line = bigquery_message.lines().next().unwrap_or_default();
    let quoted = first_line.replace('\\', "\\\\").replace('\'', "\\'");
    let expected_guard = case.expected_divergence.as_ref().and_then(|expected| {
        provenance
            .divergences
            .contains_key(expected)
            .then_some(())?;
        divergence_error(bigquery_message, expected, policy).map(|matched| (expected, matched))
    });
    if let Some((divergence, matched)) = expected_guard {
        return Verdict::Diverged {
            divergence: divergence.clone(),
            error: bigquery_message.to_owned(),
            matched: matched.replacen("DuckDB error", "BigQuery error", 1),
            rows_proven: false,
        };
    }
    if sql.contains(&format!("ERROR('{quoted}')")) {
        return Verdict::Failed {
            reason: format!(
                "the conversion's own guard raised, but DuckDB returned rows: {first_line}"
            ),
        };
    }
    let relied = provenance
        .divergences
        .keys()
        .filter(|id| {
            case.expected_divergence
                .as_ref()
                .is_none_or(|expected| expected == *id)
        })
        .find_map(|id| Some((id, divergence_error(bigquery_message, id, policy)?)));
    match relied {
        Some((divergence, matched)) => Verdict::Diverged {
            divergence: divergence.clone(),
            error: bigquery_message.to_owned(),
            matched: matched.replacen("DuckDB error", "BigQuery error", 1),
            rows_proven: false,
        },
        None => Verdict::Failed {
            reason: format!(
                "BigQuery raised, but DuckDB returned rows: {}",
                bigquery_message.lines().next().unwrap_or_default()
            ),
        },
    }
}

/// How DuckDB's `error` compares with BigQuery's recorded one: the same kind agrees, any other differs.
fn error_kinds(stored: &StoredResult, error: &str) -> ErrorCheck {
    let Some(recorded) = stored.metadata.error.as_ref() else {
        return ErrorCheck::UnknownSnowflakeError {
            errno: None,
            sqlstate: None,
        };
    };
    let Some(kind) = bigquery_evidence().failure_kind(recorded).flatten() else {
        return ErrorCheck::UnknownSnowflakeError {
            errno: recorded.errno,
            sqlstate: recorded.sqlstate.clone(),
        };
    };
    let duckdb = engine_failure(error).map(|failure| failure.kind);
    match duckdb == Some(kind) {
        true => ErrorCheck::Agrees { kind },
        false => ErrorCheck::KindMismatch {
            snowflake: kind,
            duckdb,
            error: error.to_owned(),
        },
    }
}
