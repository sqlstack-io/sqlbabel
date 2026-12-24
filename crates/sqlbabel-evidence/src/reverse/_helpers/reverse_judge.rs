//! One DuckDB case judged: DuckDB's rows for its source SQL against the target's recording of its conversion.

use std::path::Path;

use sqlbabel_compare::comparison::main::compare_with_members::compare_with_members;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_diagnostics::failures::main::engine_failure::engine_failure;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::constants::{DIGEST_DIGITS, INTERVAL_FIELDS};
use sqlbabel_policy::policy::models::{DivergenceFailure, DuckdbTarget, Policy};

use crate::cases::models::{CaseRole, LoadedCase};
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::models::ReplaySettings;
use crate::results::main::load_result::load_result;
use crate::results::models::{RecordedOutcome, SessionDefaults, StoredResult};
use crate::reverse::_helpers::file_input::replay_sql;
use crate::reverse::_helpers::source_members::source_members;
use crate::reverse::constants::{CLICKHOUSE_VERSION, STATEMENT_CONSTRUCT, UNREPLAYED_CASE};
use crate::reverse::models::ReverseJudged;
use crate::reverse::types::ReverseTarget;
use crate::verify::main::case_comparator::case_comparator;
use crate::verify::main::case_precision::case_precision;
use crate::verify::main::divergence_error::divergence_error;
use crate::verify::main::session_check::session_check;
use crate::verify::models::SessionCheck;
use crate::verify::models::{Conversion, ErrorCheck, Verdict};
use crate::verify::types::CaseConverter;

/// The verdict of `case`, its target recording read from `results`.
pub(crate) fn reverse_judge(
    (target, policy): (&dyn ReverseTarget, &Policy),
    case: &LoadedCase,
    (results, defaults): (&Path, Option<&SessionDefaults>),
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
    if case.effect.is_some()
        && let Some(judged) = target.judge_effect(case, (results, defaults), policy, converter)
    {
        return judged;
    }
    if !replayable(case) {
        return refused(
            vec![UNREPLAYED_CASE.to_owned()],
            vec![STATEMENT_CONSTRUCT.to_owned()],
        );
    }
    let binary = converter.binary_columns(case);
    let (sql, provenance) = match converter.convert(case) {
        Conversion::Converted {
            sql,
            setup,
            provenance,
            ..
        } => (target.script(&setup, sql, &binary), *provenance),
        Conversion::Refused {
            reasons,
            constructs,
        } => return refused(reasons, constructs),
    };
    let Some(sql) = sql else {
        return refused(
            vec![UNREPLAYED_CASE.to_owned()],
            vec![STATEMENT_CONSTRUCT.to_owned()],
        );
    };
    let key = target.result_key(&case.reference, &sql);
    let judged =
        |verdict: Verdict, error_check: Option<ErrorCheck>, unproven: bool| ReverseJudged {
            verdict,
            provenance: Some(provenance.clone()),
            error_check,
            key: key.clone(),
            unproven,
        };
    let mut stored = match load_result(results, &key) {
        Ok(Some(stored)) => stored,
        Ok(None) => return judged(Verdict::Pending, None, false),
        Err(error) => {
            let reason = error.to_string();
            return judged(Verdict::Failed { reason }, None, false);
        }
    };
    if policy.duckdb_target == DuckdbTarget::ClickHouse
        && (stored.metadata.warehouse_version != CLICKHOUSE_VERSION
            || stored.metadata.effective_parameters.is_none()
            || stored.metadata.session_parameters != case.session_parameters)
    {
        let reason = format!(
            "expected the ClickHouse {CLICKHOUSE_VERSION} writer session and its measured settings"
        );
        return judged(Verdict::Failed { reason }, None, true);
    }
    let unproven = match session_check(case, &stored.metadata, defaults) {
        SessionCheck::Mismatch(reason) => return judged(Verdict::Failed { reason }, None, false),
        SessionCheck::Matches => false,
        SessionCheck::Unproven => true,
    };
    if stored.metadata.source_dialect == target.dialect()
        && let Some(rows) = stored.rows.take()
    {
        stored.rows = match target.decode_rows(rows, &binary) {
            Ok(decoded) => Some(decoded),
            Err(reason) => return judged(Verdict::Failed { reason }, None, unproven),
        };
    }
    let source = match replay_sql(&case.source_sql, &sql, results) {
        Ok(source) => source,
        Err(reason) => return judged(Verdict::Failed { reason }, None, unproven),
    };
    let (verdict, error_check) = recorded_verdict(
        (target, policy),
        (case, &source),
        &stored,
        (&sql, &provenance),
    );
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

/// The verdict of a converted case whose target recording is `stored`.
fn recorded_verdict(
    (target, policy): (&dyn ReverseTarget, &Policy),
    (case, source): (&LoadedCase, &str),
    stored: &StoredResult,
    conversion: (&str, &Provenance),
) -> (Verdict, Option<ErrorCheck>) {
    let title = target.dialect().title();
    if stored.metadata.source_dialect != target.dialect() {
        let reason = format!(
            "the recording is {}'s, not {title}'s",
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
    let declared = |id: &str| {
        policy.duckdb_target == DuckdbTarget::Databricks
            && policy.divergences.contains_key(id)
            && conversion.1.divergences.contains_key(id)
    };
    let projection = if declared(INTERVAL_FIELDS) {
        Some(
            "IF(COLUMNS(*) IS NULL, NULL, [(year(COLUMNS(*))*12+month(COLUMNS(*)))::BIGINT, day(COLUMNS(*))::BIGINT, (hour(COLUMNS(*))::HUGEINT*3600000000+minute(COLUMNS(*))*60000000+microsecond(COLUMNS(*)))::BIGINT])",
        )
    } else if declared(DIGEST_DIGITS) {
        Some("CAST(COLUMNS(*) AS VARCHAR)")
    } else {
        None
    };
    let projected = projection.map(|expr| {
        format!(
            r#"SELECT {expr} AS "\0" FROM ({})"#,
            source.trim_end().trim_end_matches(';')
        )
    });
    let replayed = replay_on_engine(
        (&[], projected.as_deref().unwrap_or(source)),
        None,
        &settings,
    );
    let target_message = stored
        .metadata
        .error
        .as_ref()
        .and_then(|error| error.message.clone())
        .unwrap_or_default();
    match (&stored.rows, replayed) {
        (Some(recorded), Ok(rows)) if relies_on_members(policy, conversion.1) => {
            let groups = source_members(source)
                .and_then(|sql| replay_on_engine((&[], &sql), None, &settings));
            let verdict = match groups {
                Ok(groups) => match compare_with_members(
                    (recorded, &rows, &groups),
                    case.order,
                    &policy.comparator,
                ) {
                    Ok(()) if case.expected_divergence.is_some() => Verdict::Failed {
                        reason: format!(
                            "the case expects a divergence, but {title} matched DuckDB"
                        ),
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
            let comparator = case_comparator(policy, conversion.1, case);
            let rows = match case_precision(policy, conversion.1, rows) {
                Ok(rows) => rows,
                Err(reason) => return (Verdict::Failed { reason }, None),
            };
            match compare_with_replay(recorded, &rows, case.order, &comparator) {
                Ok(()) if case.expected_divergence.is_some() => {
                    let reason =
                        format!("the case expects a divergence, but {title} matched DuckDB");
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
                "DuckDB raised, but {title} returned rows: {}",
                error.lines().next().unwrap_or_default()
            );
            (Verdict::Failed { reason }, None)
        }
        (None, Ok(_)) => (
            target.diverged(case, &target_message, policy, conversion),
            None,
        ),
        (None, Err(error)) => {
            let check = match error_kinds(target, stored, &error) {
                ErrorCheck::Agrees { kind } => ErrorCheck::Agrees { kind },
                differs => {
                    divergence_raise(&target_message, policy, conversion.1).unwrap_or(differs)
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

/// Where both engines raised errors of different kinds: a divergence the conversion relied on whose declared error the target raised.
fn divergence_raise(
    target_message: &str,
    policy: &Policy,
    provenance: &Provenance,
) -> Option<ErrorCheck> {
    provenance
        .divergences
        .keys()
        .find(|id| divergence_error(target_message, id, policy).is_some())
        .map(|id| ErrorCheck::DivergenceRaise {
            divergence: id.clone(),
        })
}

fn error_kinds(target: &dyn ReverseTarget, stored: &StoredResult, error: &str) -> ErrorCheck {
    let Some(recorded) = stored.metadata.error.as_ref() else {
        return ErrorCheck::UnknownSnowflakeError {
            errno: None,
            sqlstate: None,
        };
    };
    let Some(kind) = target.failure_kind(recorded).flatten() else {
        return ErrorCheck::UnknownSnowflakeError {
            errno: recorded.errno,
            sqlstate: recorded.sqlstate.clone(),
        };
    };
    let duckdb = engine_failure(error)
        .map(|failure| failure.kind)
        .or_else(|| target.source_failure(error, recorded));
    match duckdb == Some(kind) {
        true => ErrorCheck::Agrees { kind },
        false => ErrorCheck::KindMismatch {
            snowflake: kind,
            duckdb,
            error: error.to_owned(),
        },
    }
}
