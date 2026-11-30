//! The phases of a clock case's check: its header, the columns reading the clock on both sides, and the columns that do not.

use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::{RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::clock::_helpers::columns::{
    ClockColumn, clock_column, kept_ulps, projected, reads_clock,
};

/// `rows`' schema without its rows.
fn header(rows: &ResultSet) -> ResultSet {
    ResultSet {
        schema: rows.schema.clone(),
        batches: Vec::new(),
    }
}

/// Why the recording's and the replay's column names and types differ, or `None` when they agree.
pub(crate) fn header_problem(
    (recorded, replayed): (&RecordedResult, &ResultSet),
    order: RowOrder,
    comparator: &ComparatorPolicy,
) -> Option<String> {
    let recorded_header = RecordedResult {
        columns: recorded.columns.clone(),
        rows: header(&recorded.rows),
    };
    compare_with_replay(&recorded_header, &header(replayed), order, comparator)
        .err()
        .map(|mismatch| mismatch.to_string())
}

/// The columns reading the clock alike on both sides, by position, or why a column reads it on one side only, as another kind, or with no known precision, or why none does.
pub(crate) fn paired_clock_columns(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    precisions: &[Option<u8>],
) -> Result<Vec<(usize, ClockColumn)>, String> {
    let mut clock_columns: Vec<(usize, ClockColumn)> = Vec::new();
    for (index, field) in recorded.rows.schema.fields().iter().enumerate() {
        let precision = precisions[index];
        let replayed_type = replayed.schema.field(index).data_type();
        match (
            clock_column(field.data_type(), precision),
            clock_column(replayed_type, precision),
        ) {
            (Ok(None), Ok(None)) => {}
            (Ok(Some(column)), Ok(Some(replayed_column))) if column == replayed_column => {
                clock_columns.push((index, column));
            }
            (Err(problem), _) | (_, Err(problem)) => {
                return Err(format!("column {index}: {problem}"));
            }
            _ => {
                return Err(format!(
                    "column {index} reads the clock on one side only, or as another kind"
                ));
            }
        }
    }
    if clock_columns.is_empty() {
        return Err("the clock case's result has no date or time column".to_owned());
    }
    Ok(clock_columns)
}

/// Why the columns other than `clock_columns` differ, compared as usual with each float limit moved to its column's new position, or `None` when they match.
pub(crate) fn others_problem(
    (recorded, replayed): (&RecordedResult, &ResultSet),
    clock_columns: &[(usize, ClockColumn)],
    order: RowOrder,
    comparator: &ComparatorPolicy,
) -> Option<String> {
    let others: Vec<usize> = (0..recorded.rows.schema.fields().len())
        .filter(|index| !reads_clock(clock_columns, *index))
        .collect();
    let (Ok(kept), Ok(replayed_kept)) = (
        projected(&recorded.rows, &others),
        projected(replayed, &others),
    ) else {
        return Some("the columns other than the clock's could not be read".to_owned());
    };
    let recorded_kept = RecordedResult {
        columns: others
            .iter()
            .map(|index| recorded.columns[*index].clone())
            .collect(),
        rows: kept,
    };
    let mut kept_comparator = comparator.clone();
    kept_comparator.float64_column_ulps = others
        .iter()
        .enumerate()
        .filter_map(|kept| kept_ulps(&comparator.float64_column_ulps, kept))
        .collect();
    compare_with_replay(&recorded_kept, &replayed_kept, order, &kept_comparator)
        .err()
        .map(|mismatch| mismatch.to_string())
}
