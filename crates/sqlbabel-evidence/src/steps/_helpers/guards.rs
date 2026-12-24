//! A step proof's guard rows: what each run of one gave, and what the outcomes must show.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::constants::{GUARDS_FILE, WRITER_GUARDS_FILE};
use crate::steps::models::{GuardOutcome, GuardRow, StepReceipt};

/// The file's lines, each parsed as one `T`.
pub(crate) fn json_lines<T: serde::de::DeserializeOwned>(
    dir: &Path,
    name: &str,
) -> Result<Vec<T>, String> {
    let text =
        std::fs::read_to_string(dir.join(name)).map_err(|error| format!("{name}: {error}"))?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(|error| format!("{name}: {error}")))
        .collect()
}

/// Whether the writer's guard outcomes show each guard firing where its rows say and no near miss raising: every row naming a guard raised that guard, every other row gave a value, and every guard and at least one near miss have a row.
pub(crate) fn guards_hold(dir: &Path, receipt: &StepReceipt) -> Result<(), String> {
    if receipt.guards.is_empty() {
        return Ok(());
    }
    let rows: Vec<GuardRow> = json_lines(dir, GUARDS_FILE)?;
    let outcomes: Vec<GuardOutcome> = json_lines(dir, WRITER_GUARDS_FILE)?;
    if rows.len() != outcomes.len() {
        return Err(format!(
            "{WRITER_GUARDS_FILE} holds {} outcomes for {} guard rows",
            outcomes.len(),
            rows.len()
        ));
    }
    for (k, (row, outcome)) in rows.iter().zip(&outcomes).enumerate() {
        let holds = match (&row.guard, outcome) {
            (Some(guard), GuardOutcome::Raised(Some(raised))) => guard == raised,
            (None, GuardOutcome::Value(_)) => true,
            _ => false,
        };
        if !holds {
            return Err(match &row.guard {
                Some(guard) => format!("guard row {k} must raise `{guard}`, not give {outcome:?}"),
                None => format!("near-miss guard row {k} must give a value, not {outcome:?}"),
            });
        }
    }
    let fired: BTreeSet<&String> = rows.iter().filter_map(|row| row.guard.as_ref()).collect();
    if let Some(guard) = receipt.guards.keys().find(|name| !fired.contains(name)) {
        return Err(format!("no guard row fires `{guard}`"));
    }
    if !rows.iter().any(|row| row.guard.is_none()) {
        return Err("no guard row is a near miss that must give a value".to_owned());
    }
    Ok(())
}
