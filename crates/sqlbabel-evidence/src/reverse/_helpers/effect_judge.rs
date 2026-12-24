//! One DuckDB effect case judged: DuckDB's run of its source statements against the target's receipt of their conversion.

use std::path::Path;

use sha2::{Digest, Sha256};
use sqlbabel_compare::comparison::main::compare_recordings::compare_recordings;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_diagnostics::failures::main::engine_failure::engine_failure;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::Policy;

use crate::cases::models::{CaseRole, CatalogueKind, EffectParts, LoadedCase, StateProbe};
use crate::replay::main::replay_with_input::replay_with_input;
use crate::replay::models::{ReplaySettings, ReplayedStatement};
use crate::results::main::load_receipt::load_receipt;
use crate::results::main::load_result::load_result;
use crate::results::models::{
    LoadedReceipt, RecordedFailure, RecordedOutcome, SessionDefaults, StatementOutcome,
    StatementResult,
};
use crate::reverse::_helpers::file_input::copy_input;
use crate::reverse::constants::{EFFECT_PROBE_REFUSED, STATEMENT_CONSTRUCT, UNREPLAYED_CASE};
use crate::reverse::models::ReverseJudged;
use crate::reverse::types::ReverseTarget;
use crate::verify::main::divergence_error::divergence_error;
use crate::verify::main::session_check::session_check;
use crate::verify::models::{EffectConversion, ErrorCheck, SessionCheck, Verdict};
use crate::verify::types::CaseConverter;

/// A converted effect case: its target setup, statements and probes.
pub(crate) type ConvertedEffect<'a> = (&'a [String], &'a [String], &'a [String]);

/// Whether the reverse arm can replay this effect on one DuckDB connection.
pub(crate) fn replayable_effect(case: &LoadedCase) -> bool {
    case.role == CaseRole::Conversion
        && case.effect.is_some()
        && case.clock.is_none()
        && case.setup_sql.is_empty()
        && case.bindings.is_empty()
}

/// The recording key of an effect conversion: the setup, statements and probes, each part labelled.
pub(crate) fn effect_key(
    target: &(impl ReverseTarget + ?Sized),
    reference: &str,
    (setup, statements, probes): ConvertedEffect<'_>,
) -> String {
    let text = [
        ("setup", setup),
        ("statements", statements),
        ("probes", probes),
    ]
    .iter()
    .map(|(part, sql)| format!("-- {part}\n{}", sql.join(";\n")))
    .collect::<Vec<String>>()
    .join("\n");
    target.result_key(reference, &text)
}

/// The hashes a target receipt of the conversion names: each converted part's canonical JSON, and the case's session parameters.
pub(crate) fn converted_parts(
    case: &LoadedCase,
    (setup, statements, probes): ConvertedEffect<'_>,
) -> EffectParts {
    let hash = |json: serde_json::Result<Vec<u8>>| -> String {
        Sha256::digest(json.unwrap_or_default())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    EffectParts {
        statements_sha256: hash(serde_json::to_vec(statements)),
        setup_sha256: hash(serde_json::to_vec(setup)),
        state_sha256: hash(serde_json::to_vec(probes)),
        parameters_sha256: hash(serde_json::to_vec(&case.session_parameters)),
    }
}

/// The verdict of effect case `case`, its target receipt read from `results`.
pub(crate) fn reverse_effect_judge(
    case: &LoadedCase,
    (results, defaults): (&Path, Option<&SessionDefaults>),
    (target, policy): (&(impl ReverseTarget + ?Sized), &Policy),
    converter: &dyn CaseConverter,
) -> ReverseJudged {
    let title = target.dialect().title();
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
    if !replayable_effect(case) {
        return refused(
            vec![UNREPLAYED_CASE.to_owned()],
            vec![STATEMENT_CONSTRUCT.to_owned()],
        );
    }
    let Some(probes) = source_probes(case) else {
        return refused(
            vec![EFFECT_PROBE_REFUSED.to_owned()],
            vec![STATEMENT_CONSTRUCT.to_owned()],
        );
    };
    let (setup, statements, converted_probes, provenance) = match converter.convert_effect(case) {
        EffectConversion::Converted {
            setup,
            statements,
            probes,
            provenance,
        } => (setup, statements, probes, *provenance),
        EffectConversion::Refused {
            reasons,
            constructs,
        } => return refused(reasons, constructs),
    };
    let converted = (
        setup.as_slice(),
        statements.as_slice(),
        converted_probes.as_slice(),
    );
    let key = effect_key(target, &case.reference, converted);
    let judged =
        |verdict: Verdict, error_check: Option<ErrorCheck>, unproven: bool| ReverseJudged {
            verdict,
            provenance: Some(provenance.clone()),
            error_check,
            key: key.clone(),
            unproven,
        };
    let failed = |reason: String| judged(Verdict::Failed { reason }, None, false);
    let stored = match load_result(results, &key) {
        Ok(Some(stored)) => stored,
        Ok(None) => return judged(Verdict::Pending, None, false),
        Err(error) => return failed(error.to_string()),
    };
    if stored.metadata.source_dialect != target.dialect()
        || stored.metadata.outcome != RecordedOutcome::Effect
    {
        return failed(format!("the recording is no {title} effect receipt"));
    }
    let unproven = match session_check(case, &stored.metadata, defaults) {
        SessionCheck::Mismatch(reason) => return failed(reason),
        SessionCheck::Matches => false,
        SessionCheck::Unproven => true,
    };
    let mut loaded = match load_receipt(results, &stored.metadata) {
        Ok(loaded) => loaded,
        Err(error) => return failed(error.to_string()),
    };
    for (before, after) in &mut loaded.probes {
        for reading in [before, after] {
            *reading = match target.decode_rows(reading.clone(), &[]) {
                Ok(decoded) => decoded,
                Err(reason) => return failed(reason),
            };
        }
    }
    if let Some(reason) = receipt_problem(case, &loaded, (converted, &provenance)) {
        return failed(reason);
    }
    let settings = ReplaySettings {
        time_zone: policy
            .session_profiles
            .get(&case.session_profile)
            .map_or_else(String::new, |profile| profile.duckdb_time_zone.clone()),
        null_order: policy.comparator.null_order.duckdb_setting().to_owned(),
    };
    let source = case
        .effect
        .as_ref()
        .map_or(&[][..], |effect| &effect.statements[..]);
    let staged = match copy_input(source, &statements, results) {
        Ok(input) => input,
        Err(reason) => return failed(reason),
    };
    let (source, file) = match &staged {
        Some((statement, file)) => (std::slice::from_ref(statement), Some(file)),
        None => (source, None),
    };
    let mut initial = probes.clone();
    if let Some(probe) = converted_probes.first()
        && probe.starts_with("BEGIN IF EXISTS (SELECT 1 FROM information_schema.tables ")
        && let Some(state) = case.effect.as_ref().and_then(|effect| effect.state.first())
        && let Some(table) = &state.table
    {
        let database = match table.split_once('.') {
            Some((db, _)) => format!("'{db}'"),
            None => "current_database()".to_owned(),
        };
        initial[0] = format!(
            "SELECT count(*) AS table_count FROM duckdb_tables() WHERE database_name = {database} AND schema_name = current_schema() AND lower(table_name) = '{}'",
            table.rsplit('.').next().unwrap_or_default()
        );
    }
    let replay =
        match replay_with_input((&case.setup, source), (&initial, &probes), &settings, file) {
            Ok(replay) => replay,
            Err(error) => return failed(format!("DuckDB failed: {error}")),
        };
    let expected = case.expected_divergence.as_deref();
    let mut checked: Option<ErrorCheck> = None;
    for (index, (recorded, replayed)) in loaded
        .receipt
        .outcomes
        .iter()
        .zip(&replay.outcomes)
        .enumerate()
    {
        if let Some(expected) = expected
            && recorded.outcome == StatementResult::Error
            && !matches!(replayed, ReplayedStatement::Raised(_))
        {
            let message = recorded
                .error
                .as_ref()
                .and_then(|error| error.message.clone())
                .unwrap_or_default();
            return match divergence_error(&message, expected, policy) {
                Some(matched) => judged(
                    Verdict::Diverged {
                        divergence: expected.to_owned(),
                        error: message,
                        matched: matched.replacen("DuckDB error", &format!("{title} error"), 1),
                        rows_proven: false,
                    },
                    None,
                    unproven,
                ),
                None => failed(format!(
                    "statement {}: {title} raised, but not the error {expected} names: {message}",
                    index + 1
                )),
            };
        }
        if let Some(rows) = loaded.returned.get(index).and_then(Option::as_ref) {
            let Some(source_rows) = replay.returned.get(index).and_then(Option::as_ref) else {
                return failed(format!(
                    "statement {}: {title} returned rows, DuckDB did not: {replayed:?}",
                    index + 1
                ));
            };
            let rows = match target.decode_rows(rows.clone(), &[]) {
                Ok(decoded) => decoded,
                Err(reason) => return failed(reason),
            };
            if let Err(mismatch) =
                compare_with_replay(&rows, source_rows, case.order, &policy.comparator)
            {
                return failed(format!("statement {} returned rows: {mismatch}", index + 1));
            }
            continue;
        }
        let readback = || {
            target.count_exception(
                (&statements, &converted_probes),
                &loaded.receipt,
                index,
                replayed,
            )
        };
        match statement_check(recorded, replayed, (target, policy), readback) {
            Ok(None) => {}
            Ok(Some(check)) => {
                let rank =
                    |check: &ErrorCheck| usize::from(!matches!(check, ErrorCheck::Agrees { .. }));
                if checked
                    .as_ref()
                    .is_none_or(|kept| rank(kept) < rank(&check))
                {
                    checked = Some(check);
                }
            }
            Err(reason) => return failed(format!("statement {}: {reason}", index + 1)),
        }
    }
    let readings = loaded
        .probes
        .iter()
        .zip(replay.before.iter().zip(&replay.after))
        .enumerate();
    for (index, ((before, after), (replayed_before, replayed_after))) in readings {
        for (phase, recorded, replayed) in [
            ("before", before, replayed_before),
            ("after", after, replayed_after),
        ] {
            if let Err(mismatch) =
                compare_with_replay(recorded, replayed, RowOrder::Bag, &policy.comparator)
            {
                return failed(format!(
                    "probe {} {phase} the statements: {mismatch}",
                    index + 1
                ));
            }
        }
    }
    if let Some(expected) = expected {
        return failed(format!(
            "the case expects {expected}, but {title} raised no error where DuckDB completed a statement"
        ));
    }
    judged(Verdict::Passed, checked, unproven)
}

fn source_probe(probe: &StateProbe) -> Option<String> {
    if matches!(probe.catalogue, Some(CatalogueKind::Session))
        && matches!(probe.names.as_slice(), [name] if matches!(name.as_str(), "timezone"))
    {
        return Some("SELECT 'timezone' AS name, current_setting('TimeZone') AS value".to_owned());
    }
    let table = probe.table.as_deref()?;
    match probe.catalogue {
        None => Some(format!("SELECT * FROM {table}")),
        Some(CatalogueKind::Columns) => {
            let (db, table) = table.split_once('.')?;
            Some(format!(
                "SELECT column_name, CAST(ordinal_position AS BIGINT) - 1 AS pos, data_type AS kind, is_nullable FROM information_schema.columns WHERE table_catalog = '{db}' AND table_schema = 'main' AND table_name = '{table}'"
            ))
        }
        Some(CatalogueKind::Comments)
            if table
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            let filter = format!(
                "database_name = current_database() AND schema_name = current_schema() AND lower(table_name) = '{}'",
                table.to_ascii_lowercase()
            );
            Some(format!(
                "SELECT '' AS field_name, comment AS remark FROM duckdb_tables() WHERE {filter} UNION ALL SELECT column_name, comment FROM duckdb_columns() WHERE {filter}"
            ))
        }
        _ => None,
    }
}

/// Read table rows or the full set of table and column comments as a multiset.
fn source_probes(case: &LoadedCase) -> Option<Vec<String>> {
    let effect = case.effect.as_ref()?;
    effect.state.iter().map(source_probe).collect()
}

/// Why `loaded` is not a fresh receipt of the conversion whose recorded states show what the case declares, if it is not.
fn receipt_problem(
    case: &LoadedCase,
    loaded: &LoadedReceipt,
    (converted, provenance): (ConvertedEffect<'_>, &Provenance),
) -> Option<String> {
    let effect = case.effect.as_ref()?;
    if let Some(expected) = &case.expected_divergence
        && !provenance.divergences.contains_key(expected)
    {
        return Some(format!(
            "the case expects {expected}, which the conversion does not rely on"
        ));
    }
    let parts = converted_parts(case, converted);
    let receipt = &loaded.receipt;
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
            "stale effect receipt: it names {part} hashing to {named}, not the conversion's"
        ));
    }
    if receipt.outcomes.len() != effect.statements.len()
        || receipt.probes.len() != effect.state.len()
    {
        return Some(format!(
            "the effect receipt records {} statement outcomes and {} probes for {} statements and {} probes",
            receipt.outcomes.len(),
            receipt.probes.len(),
            effect.statements.len(),
            effect.state.len()
        ));
    }
    if (receipt.returned_normalisation.is_some() && !effect.returning)
        || receipt.outcomes.iter().any(|outcome| {
            outcome.no_result_set
                || outcome.returned.is_some()
                    != (effect.returning && outcome.outcome == StatementResult::Done)
        })
    {
        return Some("the effect receipt disagrees with the case about returned rows".to_owned());
    }
    let changed = loaded
        .probes
        .iter()
        .any(|(before, after)| compare_recordings(before, after, RowOrder::Bag).is_err());
    match (effect.unchanged, changed) {
        _ if case.expected_divergence.is_some() => None,
        (true, true) => Some(
            "the case declares its statements leave the state unchanged, but the recorded state changed"
                .to_owned(),
        ),
        (false, false) => Some(
            "the recorded state is the same before and after the statements, so it proves no effect; a case expecting none declares `unchanged`"
                .to_owned(),
        ),
        _ => None,
    }
}

/// Whether DuckDB's outcome of one source statement is the target's of its conversion: how the errors compare where both raised, or why not.
fn statement_check(
    recorded: &StatementOutcome,
    replayed: &ReplayedStatement,
    (target, policy): (&(impl ReverseTarget + ?Sized), &Policy),
    readback: impl FnOnce() -> bool,
) -> Result<Option<ErrorCheck>, String> {
    let title = target.dialect().title();
    match (recorded.outcome, replayed) {
        (StatementResult::Error, ReplayedStatement::Raised(error)) => match &recorded.error {
            Some(failure) => Ok(Some(failure_kinds(target, failure, error))),
            None => Err("the receipt records an error without its details".to_owned()),
        },
        (StatementResult::Error, _) => {
            Err(format!("{title} raised an error, but DuckDB completed it"))
        }
        (StatementResult::Done, ReplayedStatement::Raised(error)) => {
            Err(format!("{title} completed it, but DuckDB failed: {error}"))
        }
        (StatementResult::Done, ReplayedStatement::Rows) => Err(
            "DuckDB returned rows, where an effect statement's outcome is its affected-row count"
                .to_owned(),
        ),
        (StatementResult::Done, ReplayedStatement::Counted(count)) => {
            match recorded.affected_rows {
                Some(affected) if affected == *count => Ok(None),
                Some(affected) => Err(format!("{title} affected {affected} rows, DuckDB {count}")),
                None => uncounted(
                    recorded,
                    policy,
                    readback,
                    &format!("{title} reports no count, DuckDB one"),
                ),
            }
        }
        (StatementResult::Done, ReplayedStatement::Uncounted) => match recorded.affected_rows {
            None => Ok(None),
            Some(_) => uncounted(
                recorded,
                policy,
                readback,
                &format!("DuckDB reports no count, {title} one"),
            ),
        },
    }
}

/// Accepts a count only one engine reports when the policy names the target's statement type; otherwise why not.
fn uncounted(
    recorded: &StatementOutcome,
    policy: &Policy,
    readback: impl FnOnce() -> bool,
    which: &str,
) -> Result<Option<ErrorCheck>, String> {
    match &recorded.command {
        Some(command) if policy.uncounted_statements.contains_key(command) => {
            if readback() {
                Ok(None)
            } else {
                Err(format!(
                    "{which}, and the receipt does not prove the {command} count exception"
                ))
            }
        }
        Some(command) => Err(format!(
            "{which}, and the policy's uncounted_statements does not name {command}"
        )),
        None => Err(format!(
            "{which}, and the receipt records no statement type"
        )),
    }
}

/// How DuckDB's `error` compares with the target's `recorded` one: the same kind agrees, any other differs.
fn failure_kinds(
    target: &(impl ReverseTarget + ?Sized),
    recorded: &RecordedFailure,
    error: &str,
) -> ErrorCheck {
    let Some(kind) = target.failure_kind(recorded).flatten() else {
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
