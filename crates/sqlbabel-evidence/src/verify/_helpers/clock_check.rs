//! A clock case's result: each date or time column between the engine's own clock readings, the other columns compared as usual.

use arrow::array::{Array, AsArray};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::{DataType, Int64Type, TimeUnit};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::{RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::results::models::ClockReadings;

/// The only session zone a clock bound reads, so a naive timestamp, a date or a time of day is the reading's own.
const CLOCK_ZONE: &str = "UTC";
/// Microseconds in a day.
const MICROS_PER_DAY: i64 = 86_400_000_000;
/// The fractional-second digits a microsecond holds.
const MICROSECOND_DIGITS: u8 = 6;

/// How a date or time column reads the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockColumn {
    /// A timestamp, with or without a zone, kept to `digits` fractional-second digits.
    Timestamp { digits: u8 },
    /// A date.
    Date,
    /// A time of day, kept to `digits` fractional-second digits.
    Time { digits: u8 },
}

/// Why a clock case's result is not shown: its recorded and replayed date and time columns must each lie between their own engine's readings, rounded outwards to the column's precision in the session's zone, and the other columns must match. `None` when it is shown.
pub(crate) fn clock_problem(
    (recorded, readings): (&RecordedResult, Option<&ClockReadings>),
    (replayed, before_micros, after_micros): (&ResultSet, i64, i64),
    (zone, order, comparator): (&str, RowOrder, &ComparatorPolicy),
) -> Option<String> {
    let Some(readings) = readings else {
        return Some("the clock case's recording has no clock readings".to_owned());
    };
    if zone != CLOCK_ZONE {
        return Some(format!(
            "no clock bound reads the session zone `{zone}`; only {CLOCK_ZONE} is read"
        ));
    }
    let fields = recorded.rows.schema.fields();
    if fields.len() != replayed.schema.fields().len() || readings.precisions.len() != fields.len() {
        return Some(
            "the recording, its clock readings and the replay disagree on the number of columns"
                .to_owned(),
        );
    }
    let header = |rows: &ResultSet| ResultSet {
        schema: rows.schema.clone(),
        batches: Vec::new(),
    };
    let recorded_header = RecordedResult {
        columns: recorded.columns.clone(),
        rows: header(&recorded.rows),
    };
    if let Err(mismatch) =
        compare_with_replay(&recorded_header, &header(replayed), order, comparator)
    {
        return Some(mismatch.to_string());
    }
    let mut clock_columns: Vec<(usize, ClockColumn)> = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        let precision = readings.precisions[index];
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
                return Some(format!("column {index}: {problem}"));
            }
            _ => {
                return Some(format!(
                    "column {index} reads the clock on one side only, or as another kind"
                ));
            }
        }
    }
    if clock_columns.is_empty() {
        return Some("the clock case's result has no date or time column".to_owned());
    }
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
    let others: Vec<usize> = (0..fields.len())
        .filter(|index| !clock_columns.iter().any(|(clock, _)| clock == index))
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
    compare_with_replay(&recorded_kept, &replayed_kept, order, comparator)
        .err()
        .map(|mismatch| mismatch.to_string())
}

/// How a column of `data_type` reads the clock with `precision` fractional-second digits, `None` for a column of no date or time type, and why a time or timestamp without a known precision is not read.
fn clock_column(
    data_type: &DataType,
    precision: Option<u8>,
) -> Result<Option<ClockColumn>, String> {
    let digits = || {
        precision
            .filter(|digits| *digits <= MICROSECOND_DIGITS)
            .ok_or_else(|| "a time or timestamp column with no known precision".to_owned())
    };
    Ok(Some(match data_type {
        DataType::Date32 => ClockColumn::Date,
        DataType::Timestamp(..) => ClockColumn::Timestamp { digits: digits()? },
        DataType::Time32(_) | DataType::Time64(_) => ClockColumn::Time { digits: digits()? },
        _ => return Ok(None),
    }))
}

/// Whether every value of column `index` lies between the readings, or why not.
fn column_between(
    rows: &ResultSet,
    index: usize,
    column: ClockColumn,
    (before, after): (i64, i64),
) -> Result<(), String> {
    let (low, high) = match column {
        ClockColumn::Date => (
            before.div_euclid(MICROS_PER_DAY),
            after.div_euclid(MICROS_PER_DAY),
        ),
        ClockColumn::Timestamp { digits } => outward((before, after), digits),
        ClockColumn::Time { digits } => {
            let (low, high) = outward((before, after), digits);
            let day = low.div_euclid(MICROS_PER_DAY) * MICROS_PER_DAY;
            if high - day > MICROS_PER_DAY {
                return Err(
                    "the clock readings span midnight, so no time of day lies between them"
                        .to_owned(),
                );
            }
            (low - day, high - day)
        }
    };
    for batch in &rows.batches {
        for value in column_values(batch, index)? {
            let Some(value) = value else {
                return Err("a clock value is NULL".to_owned());
            };
            if value < low || value > high {
                return Err(format!(
                    "the value {value} lies outside the readings' bounds [{low}, {high}]"
                ));
            }
        }
    }
    Ok(())
}

/// The readings in microseconds rounded outwards to `digits` fractional-second digits: the earlier down, the later up.
fn outward((before, after): (i64, i64), digits: u8) -> (i64, i64) {
    let unit = 10_i64.pow(u32::from(MICROSECOND_DIGITS - digits));
    let low = before.div_euclid(unit) * unit;
    let high = match after.rem_euclid(unit) {
        0 => after,
        _ => (after.div_euclid(unit) + 1) * unit,
    };
    (low, high)
}

/// Column `index` of `batch` as days for a date and microseconds for a time or timestamp.
fn column_values(batch: &RecordBatch, index: usize) -> Result<Vec<Option<i64>>, String> {
    let column = batch.column(index);
    let per_micro = match column.data_type() {
        DataType::Date32 => 1,
        DataType::Timestamp(unit, _) | DataType::Time32(unit) | DataType::Time64(unit) => {
            match unit {
                TimeUnit::Second => 1_000_000,
                TimeUnit::Millisecond => 1_000,
                TimeUnit::Microsecond => 1,
                TimeUnit::Nanosecond => {
                    return Err(
                        "no clock bound reads nanoseconds, finer than its readings".to_owned()
                    );
                }
            }
        }
        other => return Err(format!("no clock bound reads a column of {other}")),
    };
    let raw = cast(column, &DataType::Int64).map_err(|error| error.to_string())?;
    let raw = raw.as_primitive::<Int64Type>();
    Ok((0..raw.len())
        .map(|row| (!raw.is_null(row)).then(|| raw.value(row) * per_micro))
        .collect())
}

/// `rows` with only the columns at `indices`.
fn projected(rows: &ResultSet, indices: &[usize]) -> Result<ResultSet, arrow::error::ArrowError> {
    Ok(ResultSet {
        schema: std::sync::Arc::new(rows.schema.project(indices)?),
        batches: rows
            .batches
            .iter()
            .map(|batch| batch.project(indices))
            .collect::<Result<_, _>>()?,
    })
}
