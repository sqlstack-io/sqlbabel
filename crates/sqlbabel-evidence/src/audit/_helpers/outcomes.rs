//! Comparing one fresh recording with its stored result.

use std::path::Path;

use sqlbabel_compare::comparison::main::compare_recordings::compare_recordings;
use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::audit::models::{AuditEntry, AuditOutcome};
use crate::cases::models::LoadedCase;
use crate::errors::EvidenceError;
use crate::results::main::load_receipt::load_receipt;
use crate::results::main::load_result::load_result;
use crate::results::models::{
    EffectReceipt, LoadedReceipt, RecordedOutcome, ResultMetadata, StatementOutcome, StoredResult,
};

pub(crate) fn audit_entry(
    cases: &[LoadedCase],
    (stored, fresh): (&Path, &Path),
    hash: String,
    unordered_target: Option<EvidenceDialect>,
) -> AuditEntry {
    let case: Option<&LoadedCase> = cases.iter().find(|case| case.hash == hash);
    let order = case.map_or(RowOrder::Ordered, |case| case.order);
    let stored_result = load_result(stored, &hash);
    let fresh_result = load_result(fresh, &hash);
    AuditEntry {
        reference: case.map(|case| case.reference.clone()),
        stored_warehouse_version: warehouse_version(&stored_result),
        fresh_warehouse_version: warehouse_version(&fresh_result),
        outcome: outcome(
            (stored, stored_result),
            (fresh, fresh_result),
            order,
            unordered_target,
        ),
        hash,
    }
}

fn warehouse_version(result: &Result<Option<StoredResult>, EvidenceError>) -> Option<String> {
    match result {
        Ok(Some(stored)) => Some(stored.metadata.warehouse_version.clone()),
        Ok(None) | Err(_) => None,
    }
}

fn outcome(
    (stored_directory, stored): (&Path, Result<Option<StoredResult>, EvidenceError>),
    (fresh_directory, fresh): (&Path, Result<Option<StoredResult>, EvidenceError>),
    order: RowOrder,
    unordered_target: Option<EvidenceDialect>,
) -> AuditOutcome {
    let (stored, fresh) = match (stored, fresh) {
        (Ok(Some(stored)), Ok(Some(fresh))) => (stored, fresh),
        (Err(error), _) | (_, Err(error)) => {
            return AuditOutcome::Invalid {
                detail: error.to_string(),
            };
        }
        (Ok(None), _) | (_, Ok(None)) => {
            return AuditOutcome::Invalid {
                detail: "no stored result for this hash".to_owned(),
            };
        }
    };
    if let Some(id) = &stored.metadata.query_id_sha256 {
        match &fresh.metadata.query_id_sha256 {
            Some(fresh_id) if fresh_id == id => {
                return AuditOutcome::Invalid {
                    detail: "the re-recording carries the stored result's query id, so it is a copy, not a second run".to_owned(),
                };
            }
            None => {
                return AuditOutcome::Invalid {
                    detail: "the re-recording has no query id though the stored result has one, so it cannot be told from a copy".to_owned(),
                };
            }
            Some(_) => {}
        }
    }
    if stored.metadata.outcome == RecordedOutcome::Effect
        && fresh.metadata.outcome == RecordedOutcome::Effect
    {
        return effect_outcome(
            (stored_directory, &stored.metadata),
            (fresh_directory, &fresh.metadata),
            unordered_target,
        );
    }
    match (&stored.rows, &fresh.rows) {
        (Some(stored_rows), Some(fresh_rows)) => {
            match compare_recordings(stored_rows, fresh_rows, order) {
                Ok(()) => AuditOutcome::Matched,
                Err(mismatch) => AuditOutcome::Differed {
                    detail: mismatch.to_string(),
                },
            }
        }
        (None, None)
            if stored.metadata.outcome == RecordedOutcome::Types
                && fresh.metadata.outcome == RecordedOutcome::Types =>
        {
            match (stored.metadata.columns == fresh.metadata.columns)
                && (stored.metadata.row_count == fresh.metadata.row_count)
            {
                true => AuditOutcome::Matched,
                false => AuditOutcome::Differed {
                    detail: "the recorded column types or row count differ".to_owned(),
                },
            }
        }
        (None, None) if error_key(&stored) == error_key(&fresh) => AuditOutcome::Matched,
        _ => AuditOutcome::Differed {
            detail: format!(
                "stored outcome {:?} {:?}, fresh outcome {:?} {:?}",
                stored.metadata.outcome,
                error_key(&stored),
                fresh.metadata.outcome,
                error_key(&fresh)
            ),
        },
    }
}

fn error_key(result: &StoredResult) -> Option<(Option<i64>, Option<String>)> {
    let error = result.metadata.error.as_ref()?;
    Some((error.errno, error.sqlstate.clone()))
}

/// BigQuery and DuckDB-to-Databricks table probes read rows without ordering them. Statement results stay ordered.
fn effect_outcome(
    stored: (&Path, &ResultMetadata),
    fresh: (&Path, &ResultMetadata),
    unordered_target: Option<EvidenceDialect>,
) -> AuditOutcome {
    let probe_order = match stored.1.source_dialect {
        EvidenceDialect::Bigquery => RowOrder::Bag,
        dialect if unordered_target == Some(dialect) && fresh.1.source_dialect == dialect => {
            RowOrder::Bag
        }
        _ => RowOrder::Ordered,
    };
    match (
        load_receipt(stored.0, stored.1),
        load_receipt(fresh.0, fresh.1),
    ) {
        (Ok(stored), Ok(fresh)) => match effect_difference(&stored, &fresh, probe_order) {
            None => AuditOutcome::Matched,
            Some(detail) => AuditOutcome::Differed { detail },
        },
        (Err(error), _) | (_, Err(error)) => AuditOutcome::Invalid {
            detail: error.to_string(),
        },
    }
}

/// The first way `fresh` differs from `stored`, if any.
fn effect_difference(
    stored: &LoadedReceipt,
    fresh: &LoadedReceipt,
    probe_order: RowOrder,
) -> Option<String> {
    let parts = |receipt: &EffectReceipt| {
        (
            receipt.statements_sha256.clone(),
            receipt.setup_sha256.clone(),
            receipt.state_sha256.clone(),
            receipt.parameters_sha256.clone(),
        )
    };
    if parts(&stored.receipt) != parts(&fresh.receipt) {
        return Some(
            "the receipts record other statements, setup, probes or session parameters".to_owned(),
        );
    }
    let ending = |outcome: &StatementOutcome| {
        (
            outcome.outcome,
            outcome.affected_rows,
            outcome.command.clone(),
            outcome.no_result_set,
            outcome
                .error
                .as_ref()
                .map(|error| (error.errno, error.sqlstate.clone())),
        )
    };
    let (stored_outcomes, fresh_outcomes) = (&stored.receipt.outcomes, &fresh.receipt.outcomes);
    if stored_outcomes.len() != fresh_outcomes.len() {
        return Some(format!(
            "stored {} statement outcomes, fresh {}",
            stored_outcomes.len(),
            fresh_outcomes.len()
        ));
    }
    for (index, (before, after)) in stored_outcomes.iter().zip(fresh_outcomes).enumerate() {
        if ending(before) != ending(after) {
            return Some(format!(
                "statement {index}: stored {:?}, fresh {:?}",
                ending(before),
                ending(after)
            ));
        }
    }
    for (index, pair) in stored.returned.iter().zip(&fresh.returned).enumerate() {
        match pair {
            (Some(before), Some(after)) => {
                if let Err(mismatch) = compare_recordings(before, after, RowOrder::Ordered) {
                    return Some(format!("statement {index}'s rows: {mismatch}"));
                }
            }
            (None, None) => {}
            _ => return Some(format!("statement {index}'s rows are recorded only once")),
        }
    }
    if stored.probes.len() != fresh.probes.len() {
        return Some(format!(
            "stored {} probes, fresh {}",
            stored.probes.len(),
            fresh.probes.len()
        ));
    }
    for (index, (before, after)) in stored.probes.iter().zip(&fresh.probes).enumerate() {
        for (phase, stored_rows, fresh_rows) in [
            ("before", &before.0, &after.0),
            ("after", &before.1, &after.1),
        ] {
            if let Err(mismatch) = compare_recordings(stored_rows, fresh_rows, probe_order) {
                return Some(format!("probe {index} {phase}: {mismatch}"));
            }
        }
    }
    None
}
