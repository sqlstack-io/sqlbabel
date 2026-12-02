//! Transactions and pragmas of an effect case.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::tree::{field, identifier, refused, understood};
use crate::sqlite::conversion::constants::{FOREIGN_KEYS_PRAGMA, TRANSACTION_RULE};

/// `BEGIN [DEFERRED | IMMEDIATE | EXCLUSIVE] [TRANSACTION]`: an effect case runs on one connection, so the locking mode changes nothing it observes.
pub(crate) fn begin(payload: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    understood(payload, "transaction", &["behavior", "transaction_keyword"])?;
    let _rule = log.rule(TRANSACTION_RULE);
    Ok("BEGIN TRANSACTION".to_owned())
}

/// `COMMIT` or `END [TRANSACTION]`.
pub(crate) fn commit(payload: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    understood(payload, "commit", &["transaction_keyword"])?;
    let _rule = log.rule(TRANSACTION_RULE);
    Ok("COMMIT".to_owned())
}

/// `ROLLBACK [TRANSACTION]`; rolling back to a savepoint, which DuckDB lacks, is refused.
pub(crate) fn rollback(payload: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    let rollback = understood(
        payload,
        "rollback",
        &["transaction_keyword", "savepoint", "savepoint_keyword"],
    )?;
    if !field(rollback, "savepoint").is_null() {
        return Err(refused(
            "rollback",
            "DuckDB has no savepoints to roll back to".to_owned(),
        ));
    }
    let _rule = log.rule(TRANSACTION_RULE);
    Ok("ROLLBACK".to_owned())
}

/// Every pragma refuses: conversion drops foreign keys because SQLite does not enforce them by default, so a case that turns enforcement on must fail loudly, and no other pragma has a DuckDB equivalent.
pub(crate) fn pragma(payload: &Value) -> Result<String, Refusal> {
    let name = payload
        .get("name")
        .map(identifier)
        .transpose()?
        .unwrap_or_default();
    let reason = match name.eq_ignore_ascii_case(FOREIGN_KEYS_PRAGMA) {
        true => {
            "conversion drops foreign keys, which SQLite enforces only after PRAGMA foreign_keys = ON"
        }
        false => "no rule converts a pragma",
    };
    Err(refused("pragma", reason.to_owned()))
}
