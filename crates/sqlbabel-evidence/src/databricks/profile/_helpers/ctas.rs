//! The Databricks command tag cannot distinguish CTAS from an ordinary table definition.

use crate::databricks::profile::constants::{CREATE_PRIVATE, USE_PRIVATE};
use crate::replay::models::ReplayedStatement;
use crate::results::models::{EffectReceipt, StatementResult};

/// Require an identity projection into the full row bags the judge compares independently.
pub(crate) fn full_readback(
    (statements, probes): (&[String], &[String]),
    receipt: &EffectReceipt,
    index: usize,
    replayed: &ReplayedStatement,
) -> bool {
    let (
        [schema, create, read],
        [probe],
        [rows],
        [_, ctas, last],
        ReplayedStatement::Counted(count),
    ) = (
        statements,
        probes,
        receipt.probes.as_slice(),
        receipt.outcomes.as_slice(),
        replayed,
    )
    else {
        return false;
    };
    let Some(table) = probe
        .strip_prefix("SELECT * FROM `")
        .and_then(|s| s.strip_suffix('`'))
    else {
        return false;
    };
    if index != 1
        || schema != CREATE_PRIVATE
        || ctas.command.as_deref() != Some("CREATE TABLE")
        || ctas.outcome != StatementResult::Done
        || ctas.affected_rows.is_some()
        || last.outcome != StatementResult::Done
        || *count == 0
        || rows.after.columns.is_empty()
        || table.contains('`')
    {
        return false;
    }
    let columns = rows
        .after
        .columns
        .iter()
        .map(|c| format!("`{}`", c.name))
        .collect::<Vec<_>>();
    let projection = columns
        .iter()
        .map(|name| format!("{name} AS {name}"))
        .collect::<Vec<_>>()
        .join(", ");
    let private = format!("`s1`.`{table}`");
    if !create.starts_with(&format!(
        "CREATE TABLE {private} USING DELTA AS SELECT {projection} FROM `{table}`"
    )) {
        return false;
    }
    if read == USE_PRIVATE {
        return rows.after.row_count == *count;
    }
    let names = columns.join(", ");
    read == &format!("INSERT INTO `{table}` ({names}) SELECT {names} FROM {private}")
        && last.affected_rows == Some(*count)
        && rows.after.row_count.checked_sub(rows.before.row_count) == Some(*count)
}
