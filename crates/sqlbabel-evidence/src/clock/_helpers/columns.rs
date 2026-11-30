//! How a clock case's date and time columns read the clock, and whether their values lie between the readings.

use std::collections::BTreeMap;

use arrow::array::{Array, AsArray};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::{DataType, Int64Type, TimeUnit};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::clock::constants::{MICROS_PER_DAY, MICROSECOND_DIGITS};

/// How a date or time column reads the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClockColumn {
    /// A timestamp, with or without a zone, kept to `digits` fractional-second digits.
    Timestamp { digits: u8 },
    /// A date.
    Date,
    /// A time of day, kept to `digits` fractional-second digits.
    Time { digits: u8 },
}

/// How a column of `data_type` reads the clock with `precision` fractional-second digits, `None` for a column of no date or time type, and why a time or timestamp without a known precision is not read.
pub(crate) fn clock_column(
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
pub(crate) fn column_between(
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
    let unit = match column {
        ClockColumn::Timestamp { digits } | ClockColumn::Time { digits } => {
            10_i64.pow(u32::from(MICROSECOND_DIGITS - digits))
        }
        ClockColumn::Date => 1,
    };
    for batch in &rows.batches {
        for value in column_values(batch, index)? {
            let Some(value) = value else {
                return Err("a clock value is NULL".to_owned());
            };
            if value.rem_euclid(unit) != 0 {
                return Err(format!(
                    "the value {value} holds digits finer than the column's precision"
                ));
            }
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
pub(crate) fn projected(
    rows: &ResultSet,
    indices: &[usize],
) -> Result<ResultSet, arrow::error::ArrowError> {
    Ok(ResultSet {
        schema: std::sync::Arc::new(rows.schema.project(indices)?),
        batches: rows
            .batches
            .iter()
            .map(|batch| batch.project(indices))
            .collect::<Result<_, _>>()?,
    })
}

/// Whether column `index` is one of `clock_columns`.
pub(crate) fn reads_clock(clock_columns: &[(usize, ClockColumn)], index: usize) -> bool {
    clock_columns.iter().any(|(clock, _)| *clock == index)
}

/// The float limit of the column at `index` in the whole result, keyed by its position `kept` among the columns other than the clock's.
pub(crate) fn kept_ulps(
    ulps: &BTreeMap<usize, u64>,
    (kept, index): (usize, &usize),
) -> Option<(usize, u64)> {
    ulps.get(index).map(|ulps| (kept, *ulps))
}
