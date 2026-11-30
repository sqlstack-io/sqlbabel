//! `compare_with_members`: a recorded result and its replay, where a column may hold any of its group's values.

use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::comparison::_helpers::columns::{check_columns, row_rules};
use crate::comparison::_helpers::members::{match_members, member_rows};
use crate::comparison::_helpers::rows::decoded;
use crate::comparison::models::{Mismatch, MismatchKind, RecordedResult, RowOrder};
use crate::values::models::ResultSet;

/// Compares as `compare_with_replay`, but a column `members` lists its group's values in may hold any of them.
pub fn compare_with_members(
    (recorded, replayed, members): (&RecordedResult, &ResultSet, &ResultSet),
    order: RowOrder,
    comparator: &ComparatorPolicy,
) -> Result<(), Mismatch> {
    check_columns(recorded, replayed, comparator)?;
    let listed: Vec<usize> = replayed
        .schema
        .fields()
        .iter()
        .zip(members.schema.fields().iter())
        .enumerate()
        .filter(|(_, (value, list))| value.data_type() != list.data_type())
        .map(|(index, _)| index)
        .collect();
    if listed.is_empty() || members.schema.fields().len() != replayed.schema.fields().len() {
        return Err(Mismatch {
            kind: MismatchKind::Unsupported,
            detail: "the group values list no column's values beside the replay's".to_owned(),
        });
    }
    let rules = row_rules(recorded, order, comparator);
    let groups = member_rows(members, &listed.into_iter().collect(), &rules)?;
    match_members(
        &decoded(&recorded.rows, &rules)?,
        &groups,
        &rules,
        "recorded",
    )?;
    match_members(&decoded(replayed, &rules)?, &groups, &rules, "replayed")
}
