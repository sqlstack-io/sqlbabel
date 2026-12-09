//! The verdict for one case.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sqlbabel_compare::comparison::main::compare_recordings::compare_recordings;
use sqlbabel_compare::comparison::main::compare_with_members::compare_with_members;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_diagnostics::failures::constants::RAISE_ID_MARKER;
use sqlbabel_diagnostics::failures::main::raise_id::raise_id;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{ComparatorPolicy, DivergenceFailure, Policy};
use sqlbabel_syntax::tokens::models::SourceLocation;

use sqlbabel_compare::comparison::models::{RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::models::{CaseRole, LoadedCase};
use crate::clock::main::clock_problem::clock_problem;
use crate::constants::MICROSECOND_RESULTS_DIR;
use crate::dialects::main::evidence_profile::evidence_profile;
use crate::replay::main::members_query::members_query;
use crate::replay::main::replay_effect::replay_effect;
use crate::replay::main::replay_on_engine::replay_on_engine;
use crate::replay::main::replay_reading_clock::replay_reading_clock;
use crate::replay::models::{ReplaySettings, ReplayedStatement};
use crate::results::main::load_receipt::load_receipt;
use crate::results::main::load_result::load_result;
use crate::results::main::with_case_names::with_case_names;
use crate::results::models::{
    EffectReceipt, LoadedReceipt, RecordedFailure, RecordedOutcome, ReturnedNormalisation,
    SessionDefaults, StatementOutcome, StatementResult, StoredResult,
};
use crate::verify::_helpers::compile_errors::rejected_at_compile_time;
use crate::verify::_helpers::compile_errors::undeclared_compile_error;
use crate::verify::_helpers::error_check::error_check;
use crate::verify::_helpers::layout_check::{layout_failure, reads_clock};
use crate::verify::_helpers::microsecond_evidence::{
    differs_below_microseconds, with_microseconds,
};
use crate::verify::_helpers::replay_cache::judgement_key;
use crate::verify::_helpers::row_checks::{RowCheck, row_check};
use crate::verify::_helpers::session::{SessionCheck, session_check};
use crate::verify::models::{
    CaseVerdict, ClaimSupport, Conversion, ConvertedCase, EffectConversion, ErrorCheck, Judgement,
    ReplayCache, Verdict,
};
use crate::verify::types::{CaseConverter, FailureModes};

/// A case's verdict, what its conversion relied on, and how the two errors compare.
type Judged = (Verdict, Option<Provenance>, Option<ErrorCheck>);

/// A case's judgement, whether its result's session is unproven, and the microsecond re-recording it read.
pub(crate) type JudgedCase = (Judged, bool, Option<String>);

/// A DuckDB replay: its rows, or DuckDB's error.
type Replayed = Result<sqlbabel_compare::values::models::ResultSet, String>;

/// The verdict of `case`, recording what its recording shows of its claimed types in `support`.
pub(crate) fn judge(
    (case, support): (&LoadedCase, &mut ClaimSupport),
    (results, defaults): (&Path, Option<&SessionDefaults>),
    (policy, cache): (&Policy, Option<(&ReplayCache, &str)>),
    checks: (&dyn CaseConverter, &FailureModes),
) -> JudgedCase {
    if case.effect.is_some() {
        let (judged, unproven) = judge_effect(case, (results, defaults), policy, checks);
        return (judged, unproven, None);
    }
    let stored = match load_result(results, &case.hash) {
        Ok(Some(stored)) => stored,
        Ok(None) => return ((Verdict::Pending, None, None), false, None),
        Err(error) => {
            let failed = Verdict::Failed {
                reason: error.to_string(),
            };
            return ((failed, None, None), false, None);
        }
    };
    let finer = results
        .parent()
        .unwrap_or(results)
        .join(MICROSECOND_RESULTS_DIR);
    let (stored, receipt) = match &case.role {
        CaseRole::EquivalenceSource { .. } => (stored, None),
        _ => match with_microseconds((&case.hash, case.order), stored, &finer) {
            Ok(found) => found,
            Err(reason) => return ((Verdict::Failed { reason }, None, None), false, None),
        },
    };
    match session_check(case, &stored.metadata, defaults) {
        SessionCheck::Mismatch(reason) => {
            ((Verdict::Failed { reason }, None, None), false, receipt)
        }
        SessionCheck::Matches => (
            judge_stored((case, support), (stored, results), (policy, cache), checks),
            false,
            receipt,
        ),
        SessionCheck::Unproven => (
            judge_stored((case, support), (stored, results), (policy, cache), checks),
            true,
            receipt,
        ),
    }
}

fn judge_stored(
    (case, support): (&LoadedCase, &mut ClaimSupport),
    (stored, results): (StoredResult, &Path),
    (policy, cache): (&Policy, Option<(&ReplayCache, &str)>),
    (converter, failure_modes): (&dyn CaseConverter, &FailureModes),
) -> Judged {
    if let Some(unproven) = environment_verdict(&stored) {
        return (unproven, None, None);
    }
    if case.role == CaseRole::Typing {
        return match stored.metadata.outcome {
            RecordedOutcome::Error => (
                Verdict::Failed {
                    reason: "a typing case recorded a warehouse error, so it holds no types"
                        .to_owned(),
                },
                None,
                None,
            ),
            RecordedOutcome::Rows | RecordedOutcome::Types => (Verdict::Typed, None, None),
            RecordedOutcome::Effect => (
                Verdict::Failed {
                    reason: "a typing case recorded an effect receipt, which holds no result types"
                        .to_owned(),
                },
                None,
                None,
            ),
        };
    }
    if stored.metadata.outcome == RecordedOutcome::Effect {
        return (
            Verdict::Failed {
                reason: "the recording is an effect receipt, but the case runs no effect"
                    .to_owned(),
            },
            None,
            None,
        );
    }
    if let Some(reason) = undeclared_compile_error(case, stored.metadata.error.as_ref()) {
        return (Verdict::Failed { reason }, None, None);
    }
    if stored.metadata.outcome == RecordedOutcome::Types {
        return (
            Verdict::Failed {
                reason: "the recording keeps no values, which only a typing case may".to_owned(),
            },
            None,
            None,
        );
    }
    if let CaseRole::EquivalenceSource { canonical_hash, .. } = &case.role {
        return (
            judge_pair(case, &stored, results, canonical_hash),
            None,
            None,
        );
    }
    let (duckdb_sql, setup, provenance, raises, python) = match converter.convert(case) {
        Conversion::Converted {
            sql,
            setup,
            provenance,
            raises,
            python,
        } => (sql, setup, *provenance, raises, python),
        Conversion::Refused {
            reasons,
            constructs,
        } => {
            return (
                Verdict::Refused {
                    reasons,
                    constructs,
                    snowflake_rejected: rejected_at_compile_time(
                        case,
                        stored.metadata.error.as_ref(),
                    ),
                },
                None,
                None,
            );
        }
    };
    let claim = converter
        .source_types(case)
        .map(|claimed| claim_support(&claimed, &stored));
    let deferred = case.expected_divergence.is_some()
        && evidence_profile(case.source_dialect)
            .is_ok_and(|profile| profile.divergence_changes_types());
    if !deferred && let Some(claim) = &claim {
        match claim {
            Ok(shown) => *support = shown.clone(),
            Err(reason) => {
                return (
                    Verdict::Failed {
                        reason: reason.clone(),
                    },
                    None,
                    None,
                );
            }
        }
    }
    let converted = ConvertedCase {
        laid_out: converter.laid_out(&duckdb_sql),
        sql: duckdb_sql,
        setup,
        provenance,
        raises,
        python,
    };
    let keyed = cache
        .filter(|_| case.expected_divergence.is_none())
        .map(|(cache, context)| {
            let key = judgement_key(context, (case, &stored.metadata), &converted);
            (cache, key)
        });
    if let Some((cache, key)) = &keyed
        && let Some(known) = cache.known.get(key)
    {
        remember(cache, key.clone(), known.clone());
        return (
            known.verdict.clone(),
            known.provenance.clone(),
            known.error_check.clone(),
        );
    }
    let judged = judge_converted(
        case,
        (&stored, policy),
        (converter, failure_modes),
        converted,
    );
    if deferred {
        match (&judged.0, claim) {
            (Verdict::Diverged { .. }, _) | (_, None) => {}
            (_, Some(Ok(shown))) => *support = shown,
            (_, Some(Err(reason))) => return (Verdict::Failed { reason }, None, None),
        }
    }
    if let Some((cache, key)) = keyed.filter(|_| !matches!(judged.0, Verdict::Failed { .. })) {
        let (verdict, provenance, error_check) = judged.clone();
        remember(
            cache,
            key,
            Judgement {
                verdict,
                provenance,
                error_check,
            },
        );
    }
    judged
}

/// What `stored` shows of the result column types a converter claims, or why it contradicts them: a column recorded with another type fails unless its every cell is a NULL of no type.
fn claim_support(claimed: &[String], stored: &StoredResult) -> Result<ClaimSupport, String> {
    let mut support = ClaimSupport::default();
    if stored.metadata.outcome != RecordedOutcome::Rows {
        return Ok(support);
    }
    let columns = &stored.metadata.columns;
    let recorded: Vec<&str> = columns
        .iter()
        .map(|column| column.type_name.as_str())
        .collect();
    let mismatch = || {
        format!(
            "the conversion claims result types {} where the recording has {}",
            claimed.join(", "),
            recorded.join(", ")
        )
    };
    if recorded.len() != claimed.len() {
        return Err(mismatch());
    }
    let profile = evidence_profile(stored.metadata.source_dialect);
    for (index, (column, claimed_type)) in columns.iter().zip(claimed).enumerate() {
        let untyped = match (&profile, &stored.rows) {
            (Ok(profile), Some(rows)) => profile.untyped_nulls(rows, index),
            _ => false,
        };
        let recorded_type = match &profile {
            Ok(profile) => profile.claimable_type(&column.type_name),
            Err(_) => column.type_name.clone(),
        };
        let entry = (column.name.clone(), claimed_type.clone());
        match (recorded_type == *claimed_type, untyped) {
            (true, false) if holds_a_value(stored, index) => support.shown.push(entry),
            (true, _) => {}
            (false, true) => support.untyped.push(entry),
            (false, false) => return Err(mismatch()),
        }
    }
    Ok(support)
}

/// Whether column `index` of `stored`'s rows holds a non-NULL cell.
fn holds_a_value(stored: &StoredResult, index: usize) -> bool {
    stored.rows.as_ref().is_some_and(|rows| {
        rows.rows.batches.iter().any(|batch| {
            let column = batch.column(index);
            column.logical_null_count() < column.len()
        })
    })
}

/// Records `judgement` under `key` for the next run's cache.
fn remember(cache: &ReplayCache, key: String, judgement: Judgement) {
    cache
        .made
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key, judgement);
}

/// Replays a converted case on DuckDB and judges the replay against its recording.
fn judge_converted(
    case: &LoadedCase,
    (stored, policy): (&StoredResult, &Policy),
    (converter, failure_modes): (&dyn CaseConverter, &FailureModes),
    converted: ConvertedCase,
) -> Judged {
    let ConvertedCase {
        sql: duckdb_sql,
        setup,
        provenance,
        raises,
        python,
        laid_out,
    } = converted;
    let settings = ReplaySettings {
        time_zone: policy
            .session_profiles
            .get(&case.session_profile)
            .map_or_else(String::new, |profile| profile.duckdb_time_zone.clone()),
        null_order: policy.comparator.null_order.duckdb_setting().to_owned(),
    };
    let (replayed, readings) = match (case.clock, python.as_deref()) {
        (None, _) => (
            replay_on_engine((&setup, &duckdb_sql), python.as_deref(), &settings),
            None,
        ),
        (Some(_), Some(python)) if !python.functions.is_empty() => (
            Err("no clock bound reads a replay through Python functions".to_owned()),
            None,
        ),
        (Some(_), _) => match replay_reading_clock((&setup, &duckdb_sql), &settings) {
            Ok(clocked) => (
                Ok(clocked.rows),
                Some((clocked.before_micros, clocked.after_micros)),
            ),
            Err(error) => (Err(error), None),
        },
    };
    let layout = layout_failure(
        &laid_out,
        (&setup, &duckdb_sql),
        (&replayed, reads_clock(provenance.divergences.keys())),
        (python.as_deref(), &settings),
    );
    let duckdb_error = replayed.as_ref().err().cloned();
    let comparator = relied_comparator(policy, &provenance, case.family.as_deref());
    let members = relies_on_members(policy, &provenance);
    let verdict = match &case.expected_divergence {
        Some(divergence) => divergence_verdict(
            case,
            (stored, replayed),
            (policy, &comparator),
            (divergence, &provenance, &raises),
        ),
        None if case.clock.is_some() && members => Verdict::Failed {
            reason: "no clock bound reads a case judged by its group's members".to_owned(),
        },
        None => match (&stored.rows, &replayed, readings) {
            (Some(recorded), Ok(rows), Some((before, after))) => match clock_problem(
                (recorded, stored.metadata.clock.as_ref()),
                (rows, before, after),
                (&settings.time_zone, case.order, &comparator),
            ) {
                Some(reason) => Verdict::Failed { reason },
                None => Verdict::Passed,
            },
            _ if !members => replayed_verdict(case, (stored, replayed), &comparator, &raises),
            _ => {
                let groups = members_query(&duckdb_sql)
                    .and_then(|sql| replay_on_engine((&setup, &sql), python.as_deref(), &settings));
                members_verdict(case, (stored, replayed, groups), &comparator, &raises)
            }
        },
    };
    let verdict = match (verdict, &stored.rows) {
        (
            Verdict::Diverged {
                divergence,
                error,
                matched,
                ..
            },
            Some(recorded),
        ) => match row_check(case, recorded, (converter, policy, &settings), &divergence) {
            RowCheck::Wrong(reason) => Verdict::Failed { reason },
            RowCheck::Unreadable(error) => Verdict::Failed {
                reason: format!("the recorded rows could not be read one by one: {error}"),
            },
            checked => Verdict::Diverged {
                divergence,
                error,
                matched,
                rows_proven: matches!(checked, RowCheck::Proven),
            },
        },
        (verdict, _) => verdict,
    };
    let verdict = match layout {
        Some(reason) => Verdict::Failed { reason },
        None => verdict,
    };
    let error_check = match (&verdict, &stored.metadata.error, duckdb_error) {
        (Verdict::Passed, Some(recorded), Some(error)) => Some(error_check(
            (recorded, &error),
            &provenance,
            (policy, failure_modes),
        )),
        _ => None,
    };
    (verdict, Some(provenance), error_check)
}

/// Each result column's 64-bit float limit wider than the policy's, from its divergences for `family`.
fn relied_column_ulps(
    policy: &Policy,
    provenance: &Provenance,
    family: Option<&str>,
) -> BTreeMap<usize, u64> {
    let mut limits: BTreeMap<usize, u64> = BTreeMap::new();
    for (id, columns) in &provenance.column_divergences {
        let Some(divergence) = policy.divergences.get(id) else {
            continue;
        };
        let allowed = match divergence.float64_family_ulps.is_empty() {
            true => u64::from(divergence.float64_ulps),
            false => family
                .and_then(|family| divergence.float64_family_ulps.get(family))
                .copied()
                .unwrap_or(0),
        };
        if allowed <= u64::from(policy.comparator.float_ulps.float64) {
            continue;
        }
        for column in columns {
            let limit = limits.entry(*column).or_default();
            *limit = (*limit).max(allowed);
        }
    }
    limits
}

/// The most units in the last place any result column of `case` may differ by, beyond the policy's limit.
pub(crate) fn relied_float64_ulps(
    policy: &Policy,
    provenance: &Provenance,
    case: &LoadedCase,
) -> u64 {
    relied_column_ulps(policy, provenance, case.family.as_deref())
        .into_values()
        .max()
        .unwrap_or(0)
}

/// The policy's comparator, widening 64-bit floats and comparing array elements in any order only where a column's divergences allow it.
pub(crate) fn relied_comparator<'policy>(
    policy: &'policy Policy,
    provenance: &Provenance,
    family: Option<&str>,
) -> Cow<'policy, ComparatorPolicy> {
    let limits = relied_column_ulps(policy, provenance, family);
    let unordered = unordered_element_columns(policy, provenance);
    if limits.is_empty() && unordered.is_empty() {
        return Cow::Borrowed(&policy.comparator);
    }
    let mut comparator = policy.comparator.clone();
    comparator.float64_column_ulps = limits;
    comparator.unordered_element_columns = unordered;
    Cow::Owned(comparator)
}

/// The result columns whose arrays a relied divergence lets hold their elements in another order.
fn unordered_element_columns(policy: &Policy, provenance: &Provenance) -> BTreeSet<usize> {
    provenance
        .column_divergences
        .iter()
        .filter(|(id, _)| {
            policy
                .divergences
                .get(*id)
                .is_some_and(|divergence| divergence.failure == DivergenceFailure::Elements)
        })
        .flat_map(|(_, columns)| columns.iter().copied())
        .collect()
}

/// Passes only a declared divergence where Snowflake returned rows and DuckDB raised.
fn divergence_verdict(
    case: &LoadedCase,
    (stored, replayed): (&StoredResult, Replayed),
    (policy, comparator): (&Policy, &ComparatorPolicy),
    (divergence, provenance, raises): (&str, &Provenance, &BTreeMap<String, Vec<SourceLocation>>),
) -> Verdict {
    if !provenance.divergences.contains_key(divergence) {
        return Verdict::Failed {
            reason: format!(
                "the case expects divergence `{divergence}`, but the conversion does not rely on it"
            ),
        };
    }
    match (&stored.rows, replayed) {
        (Some(_), Err(error)) => match divergence_error(&error, divergence, policy) {
            Some(matched) => Verdict::Diverged {
                divergence: divergence.to_owned(),
                error,
                matched,
                rows_proven: false,
            },
            None => Verdict::Failed {
                reason: format!(
                    "the case expects divergence `{divergence}`, but DuckDB raised another error: {}",
                    error.lines().next().unwrap_or_default()
                ),
            },
        },
        (None, _) => Verdict::Failed {
            reason: format!(
                "the case expects divergence `{divergence}`, but {} raised an error",
                stored.metadata.source_dialect.title()
            ),
        },
        (Some(_), replayed) => match replayed_verdict(case, (stored, replayed), comparator, raises)
        {
            Verdict::Passed => Verdict::Failed {
                reason: format!(
                    "the case expects divergence `{divergence}`, but DuckDB matched Snowflake"
                ),
            },
            other => other,
        },
    }
}

/// How `error` is `divergence`'s failure: its guard's tag, or a declared native error pattern.
pub(crate) fn divergence_error(error: &str, divergence: &str, policy: &Policy) -> Option<String> {
    if error.contains(&format!("'{divergence}: "))
        || error.contains(&format!("'{divergence}{RAISE_ID_MARKER}"))
    {
        return Some(format!("the {divergence} guard's raise"));
    }
    let first_line = error.lines().next().unwrap_or_default();
    policy
        .divergences
        .get(divergence)?
        .native_errors
        .iter()
        .find(|pattern| matches_pattern(first_line, pattern))
        .map(|pattern| format!("DuckDB error matching `{pattern}`"))
}

/// Whether `text` matches `pattern` from its start, `*` standing for any run of characters.
fn matches_pattern(text: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return true;
    };
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    for part in parts {
        match rest.find(part) {
            Some(position) => rest = &rest[position + part.len()..],
            None => return false,
        }
    }
    pattern.ends_with('*') || rest.is_empty()
}

fn judge_pair(
    case: &LoadedCase,
    stored: &StoredResult,
    results: &Path,
    canonical_hash: &str,
) -> Verdict {
    let canonical = match load_result(results, canonical_hash) {
        Ok(Some(canonical)) => canonical,
        Ok(None) => return Verdict::Pending,
        Err(error) => {
            return Verdict::Failed {
                reason: error.to_string(),
            };
        }
    };
    if let Some(unproven) = environment_verdict(&canonical) {
        return unproven;
    }
    match (&stored.rows, &canonical.rows) {
        (Some(source), Some(canonical)) => {
            match compare_recordings(source, canonical, case.order) {
                Ok(()) => Verdict::Passed,
                Err(mismatch) => Verdict::Failed {
                    reason: format!("the two spellings recorded different results: {mismatch}"),
                },
            }
        }
        (None, None) if error_key(stored) == error_key(&canonical) => Verdict::Passed,
        _ => Verdict::Failed {
            reason: "one spelling raised an error and the other did not, or the errors differ"
                .to_owned(),
        },
    }
}

/// Unproven where `result` recorded an error answering the recording's environment rather than the case, which shows nothing about a conversion.
fn environment_verdict(result: &StoredResult) -> Option<Verdict> {
    let why = result.metadata.error.as_ref()?.environment.as_deref()?;
    Some(Verdict::Unproven {
        reason: format!("the recording answers its environment, not the case: {why}"),
    })
}

fn error_key(result: &StoredResult) -> Option<(Option<i64>, Option<String>)> {
    let error = result.metadata.error.as_ref()?;
    Some((error.errno, error.sqlstate.clone()))
}

fn replayed_verdict(
    case: &LoadedCase,
    (stored, replayed): (&StoredResult, Replayed),
    comparator: &ComparatorPolicy,
    raises: &BTreeMap<String, Vec<SourceLocation>>,
) -> Verdict {
    match (&stored.rows, replayed) {
        (None, Err(_)) => Verdict::Passed,
        (None, Ok(_)) => Verdict::Failed {
            reason: format!(
                "{} raised error {}, but DuckDB returned rows",
                stored.metadata.source_dialect.title(),
                stored.metadata.error.as_ref().map_or_else(
                    || "unknown".to_owned(),
                    |error| format!(
                        "{} (SQLSTATE {})",
                        error.errno.unwrap_or_default(),
                        error.sqlstate.as_deref().unwrap_or("unknown")
                    )
                )
            ),
        },
        (Some(_), Err(error)) => Verdict::Failed {
            reason: format!(
                "Snowflake returned rows, but DuckDB failed{}: {error}",
                raised_at(&error, raises)
            ),
        },
        (Some(recorded), Ok(replayed)) => {
            match compare_with_replay(recorded, &replayed, case.order, comparator) {
                Ok(()) => Verdict::Passed,
                Err(mismatch) => microsecond_verdict(case, recorded, &replayed, comparator)
                    .unwrap_or_else(|| Verdict::Failed {
                        reason: mismatch.to_string(),
                    }),
            }
        }
    }
}

/// Whether the conversion relies on a divergence returning any one of a group's values.
fn relies_on_members(policy: &Policy, provenance: &Provenance) -> bool {
    provenance.divergences.keys().any(|id| {
        policy
            .divergences
            .get(id)
            .is_some_and(|divergence| divergence.failure == DivergenceFailure::Member)
    })
}

/// The verdict where a column may hold any value of its group: both engines' values must be among the group's.
fn members_verdict(
    case: &LoadedCase,
    (stored, replayed, groups): (&StoredResult, Replayed, Replayed),
    comparator: &ComparatorPolicy,
    raises: &BTreeMap<String, Vec<SourceLocation>>,
) -> Verdict {
    match (&stored.rows, replayed, groups) {
        (Some(recorded), Ok(replayed), Ok(groups)) => {
            match compare_with_members((recorded, &replayed, &groups), case.order, comparator) {
                Ok(()) => Verdict::Passed,
                Err(mismatch) => Verdict::Failed {
                    reason: mismatch.to_string(),
                },
            }
        }
        (Some(_), Ok(_), Err(error)) => Verdict::Failed {
            reason: format!("the values each group holds could not be read: {error}"),
        },
        (_, replayed, _) => replayed_verdict(case, (stored, replayed), comparator, raises),
    }
}

/// Unproven when the replay differs only in sub-microsecond digits the recording truncated.
fn microsecond_verdict(
    case: &LoadedCase,
    recorded: &sqlbabel_compare::comparison::models::RecordedResult,
    replayed: &sqlbabel_compare::values::models::ResultSet,
    comparator: &ComparatorPolicy,
) -> Option<Verdict> {
    match differs_below_microseconds(recorded, replayed, case.order, comparator) {
        Ok(true) => Some(Verdict::Unproven {
            reason: "the connector stored a time column in a coarser unit than its type declares, \
                     as Snowflake's does with nanoseconds outside their range and Databricks's JSON \
                     results do with every timestamp, and DuckDB's values differ only below it"
                .to_owned(),
        }),
        Ok(false) => None,
        Err(error) => Some(Verdict::Failed {
            reason: format!("the replay's sub-microsecond digits could not be dropped: {error}"),
        }),
    }
}

/// ` at <line>:<column>, …` for the source expressions whose raise `error` is, if it names one.
fn raised_at(error: &str, raises: &BTreeMap<String, Vec<SourceLocation>>) -> String {
    let Some(locations) = raise_id(error).and_then(|id| raises.get(id)) else {
        return String::new();
    };
    let places: Vec<String> = locations
        .iter()
        .map(|location| format!("{}:{}", location.line, location.column))
        .collect();
    format!(" at {} of the source", places.join(", "))
}

/// The claimed columns of `support` that no case of its form records with a value of the claimed type, each as `` `column` as TYPE ``.
fn unshown_claims(
    support: &ClaimSupport,
    form_shows: Option<&BTreeSet<&(String, String)>>,
) -> Vec<String> {
    support
        .untyped
        .iter()
        .filter(|entry| form_shows.is_none_or(|shows| !shows.contains(entry)))
        .map(|(column, claimed)| format!("`{column}` as {claimed}"))
        .collect()
}

/// `judged`'s verdicts, each case of a form whose untyped column no case of the form shows the claimed type of failed, naming the column.
pub(crate) fn shown_type_claims(
    judged: Vec<(CaseVerdict, String, ClaimSupport)>,
) -> Vec<CaseVerdict> {
    let mut shown: BTreeMap<&str, BTreeSet<&(String, String)>> = BTreeMap::new();
    for (_, form, support) in &judged {
        shown
            .entry(form.as_str())
            .or_default()
            .extend(&support.shown);
    }
    let unshown: Vec<Option<String>> = judged
        .iter()
        .map(|(_, form, support)| {
            let missing = unshown_claims(support, shown.get(form.as_str()));
            (!missing.is_empty()).then(|| {
                format!(
                    "form {form}: every recorded cell of claimed column {} is NULL, and no case of the form records a non-NULL cell of that type there",
                    missing.join(", ")
                )
            })
        })
        .collect();
    judged
        .into_iter()
        .zip(unshown)
        .map(|((verdict, _, _), reason)| match reason {
            Some(reason) => CaseVerdict {
                verdict: Verdict::Failed { reason },
                provenance: None,
                error_check: None,
                snowflake_message: None,
                float64_ulps: None,
                ..verdict
            },
            None => verdict,
        })
        .collect()
}

/// The verdict of effect case `case`, what its conversion relied on, how its errors compare, and whether its session is unproven.
fn judge_effect(
    case: &LoadedCase,
    (results, defaults): (&Path, Option<&SessionDefaults>),
    policy: &Policy,
    (converter, failure_modes): (&dyn CaseConverter, &FailureModes),
) -> ((Verdict, Option<Provenance>, Option<ErrorCheck>), bool) {
    let failed = |reason: String| ((Verdict::Failed { reason }, None, None), false);
    let stored = match load_result(results, &case.hash) {
        Ok(Some(stored)) => stored,
        Ok(None) => return ((Verdict::Pending, None, None), false),
        Err(error) => return failed(error.to_string()),
    };
    if stored.metadata.outcome != RecordedOutcome::Effect {
        return failed("an effect case's recording holds no effect receipt".to_owned());
    }
    let unproven = match session_check(case, &stored.metadata, defaults) {
        SessionCheck::Mismatch(reason) => return failed(reason),
        SessionCheck::Matches => false,
        SessionCheck::Unproven => true,
    };
    let loaded = match load_receipt(results, &stored.metadata) {
        Ok(loaded) => loaded,
        Err(error) => return failed(error.to_string()),
    };
    if let Some(reason) = receipt_problem(case, &loaded) {
        return failed(reason);
    }
    let judged = match converter.convert_effect(case) {
        EffectConversion::Refused {
            reasons,
            constructs,
        } => (
            Verdict::Refused {
                reasons,
                constructs,
                snowflake_rejected: false,
            },
            None,
            None,
        ),
        EffectConversion::Converted {
            setup,
            statements,
            probes,
            provenance,
        } => replayed_judgement(
            (case, &loaded, policy),
            (&setup, &statements, &probes),
            *provenance,
            failure_modes,
        ),
    };
    (judged, unproven)
}

/// Why `loaded` is not a fresh receipt of `case` whose recorded states show what the case declares, if it is not.
fn receipt_problem(case: &LoadedCase, loaded: &LoadedReceipt) -> Option<String> {
    let (Some(effect), Some(parts)) = (&case.effect, effect_parts(case)) else {
        return Some("the case holds no effect".to_owned());
    };
    if case.expected_divergence.is_some() {
        return Some("an effect case declares no divergence".to_owned());
    }
    let receipt: &EffectReceipt = &loaded.receipt;
    let stale = [
        (
            "statements",
            &parts.statements_sha256,
            &receipt.statements_sha256,
        ),
        ("setup", &parts.setup_sha256, &receipt.setup_sha256),
        ("probes", &parts.state_sha256, &receipt.state_sha256),
        (
            "session parameters",
            &parts.parameters_sha256,
            &receipt.parameters_sha256,
        ),
    ];
    if let Some((part, _, named)) = stale.iter().find(|(_, case, named)| case != named) {
        return Some(format!(
            "stale effect receipt: it names {part} hashing to {named}, not the case's"
        ));
    }
    if receipt.outcomes.len() != effect.statements.len() {
        return Some(format!(
            "the effect receipt records {} statement outcomes for {} statements",
            receipt.outcomes.len(),
            effect.statements.len()
        ));
    }
    if receipt.probes.len() != effect.state.len() {
        return Some(format!(
            "the effect receipt records {} probes for {} in the case",
            receipt.probes.len(),
            effect.state.len()
        ));
    }
    if let Some(index) = receipt.outcomes.iter().position(|outcome| {
        outcome.no_result_set
            && (!effect.returning
                || outcome.outcome != StatementResult::Done
                || outcome.returned.is_some())
    }) {
        return Some(format!(
            "the effect receipt says statement {} returned no result set, which only a completed statement without rows of a case recording returned rows can",
            index + 1
        ));
    }
    if let Some(index) = receipt.outcomes.iter().position(|outcome| {
        let done = outcome.outcome == StatementResult::Done;
        outcome.returned.is_some() != (effect.returning && done && !outcome.no_result_set)
    }) {
        return Some(format!(
            "the effect receipt {} the rows statement {} returned, which the case {}",
            if effect.returning { "omits" } else { "records" },
            index + 1,
            if effect.returning {
                "records"
            } else {
                "does not record"
            }
        ));
    }
    if receipt.returned_normalisation.is_some() && !effect.returning {
        return Some(
            "the effect receipt says how it wrote the names in rows its statements returned, which the case does not record"
                .to_owned(),
        );
    }
    let changed = loaded
        .probes
        .iter()
        .any(|(before, after)| compare_recordings(before, after, RowOrder::Ordered).is_err());
    match (effect.unchanged, changed) {
        (true, true) => Some(
            "the case declares its statements leave the state unchanged, but the recorded \
             state changed"
                .to_owned(),
        ),
        (false, false) => Some(
            "the recorded state is the same before and after the statements, so it proves \
             no effect; a case expecting none declares `unchanged`"
                .to_owned(),
        ),
        _ => None,
    }
}

/// The converted case replayed on DuckDB and judged against the receipt.
fn replayed_judgement(
    (case, loaded, policy): (&LoadedCase, &LoadedReceipt, &Policy),
    (setup, statements, probes): (&[String], &[String], &[String]),
    provenance: Provenance,
    failure_modes: &FailureModes,
) -> (Verdict, Option<Provenance>, Option<ErrorCheck>) {
    let failed = |reason: String, provenance: Provenance| {
        (Verdict::Failed { reason }, Some(provenance), None)
    };
    if statements.len() != loaded.receipt.outcomes.len() || probes.len() != loaded.probes.len() {
        return failed(
            format!(
                "the conversion has {} statements and {} probes where the case has {} and {}",
                statements.len(),
                probes.len(),
                loaded.receipt.outcomes.len(),
                loaded.probes.len()
            ),
            provenance,
        );
    }
    let settings = ReplaySettings {
        time_zone: policy
            .session_profiles
            .get(&case.session_profile)
            .map_or_else(String::new, |profile| profile.duckdb_time_zone.clone()),
        null_order: policy.comparator.null_order.duckdb_setting().to_owned(),
    };
    let replay = match replay_effect((setup, statements, probes), &settings) {
        Ok(replay) => replay,
        Err(error) => return failed(format!("DuckDB failed: {error}"), provenance),
    };
    let comparator = relied_comparator(policy, &provenance, case.family.as_deref());
    let mut checked = None;
    for (index, (recorded, replayed)) in loaded
        .receipt
        .outcomes
        .iter()
        .zip(&replay.outcomes)
        .enumerate()
    {
        let returned = (
            loaded.returned.get(index).and_then(Option::as_ref),
            replay.returned.get(index).and_then(Option::as_ref),
        );
        if let (Some(recorded_rows), replayed_rows) = returned {
            let checked_rows = match replayed_rows {
                Some(rows) => match loaded.receipt.returned_normalisation {
                    Some(ReturnedNormalisation::CaseNames) => {
                        with_case_names(rows, false).map(Cow::Owned)
                    }
                    Some(ReturnedNormalisation::CaseFacts) => {
                        with_case_names(rows, true).map(Cow::Owned)
                    }
                    None => Ok(Cow::Borrowed(rows)),
                }
                .and_then(|rows| {
                    compare_with_replay(recorded_rows, &rows, case.order, &comparator)
                        .map_err(|mismatch| format!("the rows it returned: {mismatch}"))
                }),
                None => Err(format!(
                    "the source engine returned rows, but DuckDB {}",
                    match replayed {
                        ReplayedStatement::Raised(error) => format!("failed: {error}"),
                        _ => "returned none".to_owned(),
                    }
                )),
            };
            if let Err(reason) = checked_rows {
                return failed(format!("statement {}: {reason}", index + 1), provenance);
            }
            continue;
        }
        match outcome_check(recorded, replayed, policy) {
            Ok(None) => {}
            Ok(Some((failure, error))) => {
                let check = error_check((failure, error), &provenance, (policy, failure_modes));
                let rank = |check: &ErrorCheck| match check {
                    ErrorCheck::Agrees { .. } => 0,
                    ErrorCheck::DivergenceRaise { .. } => 1,
                    _ => 2,
                };
                if checked
                    .as_ref()
                    .is_none_or(|kept| rank(kept) < rank(&check))
                {
                    checked = Some(check);
                }
            }
            Err(reason) => return failed(format!("statement {}: {reason}", index + 1), provenance),
        }
    }
    let phases = loaded
        .probes
        .iter()
        .zip(replay.before.iter().zip(&replay.after))
        .enumerate();
    for (index, ((before, after), (replayed_before, replayed_after))) in phases {
        for (phase, recorded, replayed) in [
            ("before", before, replayed_before),
            ("after", after, replayed_after),
        ] {
            if let Err(reason) = probe_check(recorded, replayed, &comparator) {
                return failed(
                    format!("probe {} {phase} the statements: {reason}", index + 1),
                    provenance,
                );
            }
        }
    }
    (Verdict::Passed, Some(provenance), checked)
}
/// Whether DuckDB's outcome of one statement is the recorded one: the error pair to compare when both raised, or why not.
fn outcome_check<'a>(
    recorded: &'a StatementOutcome,
    replayed: &'a ReplayedStatement,
    policy: &Policy,
) -> Result<Option<(&'a RecordedFailure, &'a str)>, String> {
    match (recorded.outcome, replayed) {
        (StatementResult::Error, ReplayedStatement::Raised(error)) => match &recorded.error {
            Some(failure) => Ok(Some((failure, error.as_str()))),
            None => Err("the receipt records an error without its details".to_owned()),
        },
        (StatementResult::Error, _) => {
            Err("the source engine raised an error, but DuckDB completed it".to_owned())
        }
        (StatementResult::Done, ReplayedStatement::Raised(error)) => Err(format!(
            "the source engine completed it, but DuckDB failed: {error}"
        )),
        (StatementResult::Done, ReplayedStatement::Rows) => Err(
            "DuckDB returned rows, where an effect statement's outcome is its affected-row count"
                .to_owned(),
        ),
        (StatementResult::Done, ReplayedStatement::Counted(count)) => {
            match recorded.affected_rows {
                Some(affected) if affected == *count => Ok(None),
                Some(affected) => Err(format!(
                    "the source engine affected {affected} rows, DuckDB {count}"
                )),
                None => uncounted(
                    recorded,
                    policy,
                    "the source engine reports no count, DuckDB one",
                ),
            }
        }
        (StatementResult::Done, ReplayedStatement::Uncounted) => match recorded.affected_rows {
            None => Ok(None),
            Some(_) => uncounted(
                recorded,
                policy,
                "DuckDB reports no count, the source engine one",
            ),
        },
    }
}

/// Accepts a count only one engine reports when the policy names the recorded command; otherwise why not.
fn uncounted<T>(
    recorded: &StatementOutcome,
    policy: &Policy,
    which: &str,
) -> Result<Option<T>, String> {
    match &recorded.command {
        Some(command) if policy.uncounted_statements.contains_key(command) => Ok(None),
        Some(command) => Err(format!(
            "{which}, and the policy's uncounted_statements does not name {command}"
        )),
        None => Err(format!("{which}, and the receipt records no command")),
    }
}

/// Why a probe's replayed rows are not its recorded ones, if they are not; probes sort their rows, so order counts.
fn probe_check(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    comparator: &ComparatorPolicy,
) -> Result<(), String> {
    compare_with_replay(recorded, replayed, RowOrder::Ordered, comparator)
        .map_err(|mismatch| mismatch.to_string())
}
