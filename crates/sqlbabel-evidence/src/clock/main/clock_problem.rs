//! `clock_problem`: a clock case's result, each date or time column between the engine's own clock readings, the other columns compared as usual.

use sqlbabel_compare::comparison::models::{RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::constants::UTC_ZONE_SPELLINGS;
use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::clock::_helpers::columns::column_between;
use crate::clock::_helpers::phases::{header_problem, others_problem, paired_clock_columns};
use crate::clock::constants::CLOCK_ZONE;
use crate::results::models::ClockReadings;

/// Why a clock case's result is not shown: its recorded and replayed date and time columns must each lie between their own engine's readings, rounded outwards to the column's precision in the session's zone, and the other columns must match. `None` when it is shown.
pub fn clock_problem(
    (recorded, readings): (&RecordedResult, Option<&ClockReadings>),
    (replayed, before_micros, after_micros): (&ResultSet, i64, i64),
    (zone, order, comparator): (&str, RowOrder, &ComparatorPolicy),
) -> Option<String> {
    let Some(readings) = readings else {
        return Some("the clock case's recording has no clock readings".to_owned());
    };
    if !UTC_ZONE_SPELLINGS.contains(&zone) {
        return Some(format!(
            "no clock bound reads the session zone `{zone}`; only {CLOCK_ZONE} is read, however it is spelled"
        ));
    }
    let fields = recorded.rows.schema.fields();
    if fields.len() != replayed.schema.fields().len() || readings.precisions.len() != fields.len() {
        return Some(
            "the recording, its clock readings and the replay disagree on the number of columns"
                .to_owned(),
        );
    }
    if let Some(problem) = header_problem((recorded, replayed), order, comparator) {
        return Some(problem);
    }
    let clock_columns = match paired_clock_columns(recorded, replayed, &readings.precisions) {
        Ok(columns) => columns,
        Err(problem) => return Some(problem),
    };
    let sides = [
        (
            "the recording",
            &recorded.rows,
            (readings.before_micros, readings.after_micros),
        ),
        ("the replay", replayed, (before_micros, after_micros)),
    ];
    for (side, rows, bounds) in sides {
        for &(index, column) in &clock_columns {
            if let Err(problem) = column_between(rows, index, column, bounds) {
                return Some(format!("{side}'s column {index}: {problem}"));
            }
        }
    }
    others_problem((recorded, replayed), &clock_columns, order, comparator)
}
