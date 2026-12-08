//! BigQuery results: each cell stored as the text the jobs API returns for it, decoded by its column's type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, Decimal128Array, Float64Array, Int64Array,
    IntervalMonthDayNanoArray, StringArray, TimestampMicrosecondArray,
};
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{DataType, Field, IntervalMonthDayNano, IntervalUnit, Schema, TimeUnit};
use arrow::record_batch::RecordBatch;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::bigquery::profile::constants::{
    BOOL_TYPE, BYTES_TYPE, DATE_TYPE, DATETIME_TYPE, FALSE_TEXT, FLOAT64_TYPE, INT64_TYPE,
    INTERVAL_FRACTION_DIGITS, INTERVAL_TYPE, JSON_TYPE, MICROS_PER_SECOND, MICROSECOND_DIGITS,
    MINUTES_PER_HOUR, MONTHS_PER_YEAR, NANOS_PER_MICRO, NESTED_TYPE_STARTS, NUMERIC_PRECISION,
    NUMERIC_SCALE, NUMERIC_TYPE, SECONDS_PER_MINUTE, SPECIAL_FLOATS, STRING_TYPE, TIME_TYPE,
    TIMESTAMP_TYPE, TRUE_TEXT, UTC_ZONE,
};
use crate::errors::EvidenceError;
use crate::results::models::ResultMetadata;

/// How a BigQuery column's cells decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cells {
    /// `INT64`: a signed decimal integer.
    Int64,
    /// `FLOAT64`: text that reads back to the same double, or `NaN`, `Infinity` and `-Infinity`.
    Float64,
    /// `NUMERIC`: a decimal with at most nine digits after the point.
    Numeric,
    /// `BOOL`: `true` or `false`.
    Bool,
    /// `BYTES`: standard base64.
    Bytes,
    /// `DATE`: `YYYY-MM-DD`.
    Date,
    /// `DATETIME`: `YYYY-MM-DDTHH:MM:SS`, then up to six digits of a second.
    Datetime,
    /// `TIME`: `HH:MM:SS`, then up to six digits of a second.
    Time,
    /// `TIMESTAMP`: microseconds since the Unix epoch, a signed integer.
    Timestamp,
    /// `INTERVAL`: `Y-M D H:M:S`, then up to nine digits of a second, each part signed; a part below a microsecond fails.
    Interval,
    /// Kept as BigQuery's text, as `STRING` and every type no DuckDB type equals.
    Text,
}

/// A BigQuery result's rows, each text column decoded by its recorded type.
pub(crate) fn cell_result(
    metadata: &ResultMetadata,
    rows: &ResultSet,
) -> Result<RecordedResult, EvidenceError> {
    let label = &metadata.case_hash;
    let invalid = |message: String| EvidenceError::InvalidResult(format!("{label}: {message}"));
    let columns = &metadata.columns;
    if rows.schema.fields().len() != columns.len() {
        return Err(invalid(format!(
            "the Arrow file has {} columns, the metadata describes {}",
            rows.schema.fields().len(),
            columns.len()
        )));
    }
    let rows_read: usize = rows.batches.iter().map(RecordBatch::num_rows).sum();
    if metadata.row_count != Some(rows_read as u64) {
        return Err(invalid(format!(
            "the Arrow file has {rows_read} rows, the metadata says {:?}",
            metadata.row_count
        )));
    }
    let kinds: Vec<Cells> = columns
        .iter()
        .map(|column| cells(&column.type_name))
        .collect::<Result<_, _>>()
        .map_err(invalid)?;
    let fields: Vec<Field> = columns
        .iter()
        .zip(&kinds)
        .map(|(column, kind)| Field::new(&column.name, data_type(*kind), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(kinds.len());
        for ((array, kind), column) in batch.columns().iter().zip(&kinds).zip(columns) {
            let decoded = decoded(array.as_ref(), *kind).map_err(|message| {
                invalid(format!(
                    "column `{}` of type {}: {message}",
                    column.name, column.type_name
                ))
            })?;
            arrays.push(decoded);
        }
        let batch = RecordBatch::try_new(Arc::clone(&schema), arrays)
            .map_err(|error| invalid(error.to_string()))?;
        batches.push(batch);
    }
    let recorded_columns: Vec<RecordedColumn> = columns
        .iter()
        .map(|column| RecordedColumn {
            name: column.name.clone(),
            snowflake_type: column.type_name.clone(),
            sub_microsecond_checked: false,
        })
        .collect();
    Ok(RecordedResult {
        columns: recorded_columns,
        rows: ResultSet { schema, batches },
    })
}

/// How cells of the recorded type `type_name` decode, or why they cannot: an array, a struct, or a type no DuckDB type equals.
fn cells(type_name: &str) -> Result<Cells, String> {
    if NESTED_TYPE_STARTS
        .iter()
        .any(|start| type_name.starts_with(start))
    {
        return Err(format!(
            "a {type_name} column is not recorded: no comparison reads an array or a struct"
        ));
    }
    match type_name {
        INT64_TYPE => Ok(Cells::Int64),
        FLOAT64_TYPE => Ok(Cells::Float64),
        NUMERIC_TYPE => Ok(Cells::Numeric),
        BOOL_TYPE => Ok(Cells::Bool),
        BYTES_TYPE => Ok(Cells::Bytes),
        DATE_TYPE => Ok(Cells::Date),
        DATETIME_TYPE => Ok(Cells::Datetime),
        TIME_TYPE => Ok(Cells::Time),
        TIMESTAMP_TYPE => Ok(Cells::Timestamp),
        INTERVAL_TYPE => Ok(Cells::Interval),
        STRING_TYPE | JSON_TYPE => Ok(Cells::Text),
        _ => Err(format!(
            "a {type_name} column is not recorded: no DuckDB type equals it"
        )),
    }
}

/// The Arrow type cells of `kind` decode to.
fn data_type(kind: Cells) -> DataType {
    match kind {
        Cells::Int64 => DataType::Int64,
        Cells::Float64 => DataType::Float64,
        Cells::Numeric => DataType::Decimal128(NUMERIC_PRECISION, NUMERIC_SCALE),
        Cells::Bool => DataType::Boolean,
        Cells::Bytes => DataType::Binary,
        Cells::Date => DataType::Date32,
        Cells::Datetime => DataType::Timestamp(TimeUnit::Microsecond, None),
        Cells::Time => DataType::Time64(TimeUnit::Microsecond),
        Cells::Timestamp => DataType::Timestamp(TimeUnit::Microsecond, Some(UTC_ZONE.into())),
        Cells::Interval => DataType::Interval(IntervalUnit::MonthDayNano),
        Cells::Text => DataType::Utf8,
    }
}

/// The text cells of `array` decoded as `kind`.
fn decoded(array: &dyn Array, kind: Cells) -> Result<ArrayRef, String> {
    let texts = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the cells are not text".to_owned())?;
    Ok(match kind {
        Cells::Text => Arc::new(texts.clone()),
        Cells::Int64 => Arc::new(Int64Array::from(each(texts, int64)?)),
        Cells::Float64 => Arc::new(Float64Array::from(each(texts, float64)?)),
        Cells::Numeric => Arc::new(
            Decimal128Array::from(each(texts, numeric)?)
                .with_precision_and_scale(NUMERIC_PRECISION, NUMERIC_SCALE)
                .map_err(|error| error.to_string())?,
        ),
        Cells::Bool => Arc::new(BooleanArray::from(each(texts, boolean)?)),
        Cells::Bytes => Arc::new(BinaryArray::from_iter(each(texts, bytes)?)),
        Cells::Date | Cells::Datetime | Cells::Time => strict_cast(texts, &data_type(kind))?,
        Cells::Timestamp => {
            Arc::new(TimestampMicrosecondArray::from(each(texts, int64)?).with_timezone(UTC_ZONE))
        }
        Cells::Interval => Arc::new(IntervalMonthDayNanoArray::from(each(texts, interval)?)),
    })
}

/// `texts` cast to `data_type` by Arrow, failing on the first cell it cannot read.
fn strict_cast(texts: &StringArray, data_type: &DataType) -> Result<ArrayRef, String> {
    let options = CastOptions {
        safe: false,
        ..CastOptions::default()
    };
    cast_with_options(texts, data_type, &options).map_err(|error| error.to_string())
}

/// Every cell of `texts` read by `read`, NULL kept, or the first cell it cannot read.
fn each<T>(
    texts: &StringArray,
    read: fn(&str) -> Result<T, String>,
) -> Result<Vec<Option<T>>, String> {
    texts
        .iter()
        .map(|cell| cell.map(read).transpose())
        .collect()
}

/// An `INT64` cell.
fn int64(text: &str) -> Result<i64, String> {
    text.parse::<i64>()
        .map_err(|_| format!("`{text}` is not an INT64"))
}

/// A `FLOAT64` cell, its special values spelt as BigQuery writes them.
fn float64(text: &str) -> Result<f64, String> {
    if let Some((_, value)) = SPECIAL_FLOATS
        .iter()
        .find(|(spelling, _)| *spelling == text)
    {
        return Ok(*value);
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ => Err(format!("`{text}` is not a FLOAT64")),
    }
}

/// A `NUMERIC` cell as its value times 10^9, exactly.
fn numeric(text: &str) -> Result<i128, String> {
    let wrong = || format!("`{text}` is not a NUMERIC");
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty()
        || !digits(whole)
        || !digits(fraction)
        || fraction.len() > NUMERIC_SCALE as usize
    {
        return Err(wrong());
    }
    let padded = format!("{whole}{fraction:0<width$}", width = NUMERIC_SCALE as usize);
    if padded.trim_start_matches('0').len() > NUMERIC_PRECISION as usize {
        return Err(wrong());
    }
    let magnitude: i128 = padded.parse().map_err(|_| wrong())?;
    Ok(if negative { -magnitude } else { magnitude })
}

/// A `BOOL` cell.
fn boolean(text: &str) -> Result<bool, String> {
    match text {
        TRUE_TEXT => Ok(true),
        FALSE_TEXT => Ok(false),
        _ => Err(format!("`{text}` is not a BOOL")),
    }
}

/// A `BYTES` cell.
fn bytes(text: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(text)
        .map_err(|_| format!("`{text}` is not base64"))
}

/// An `INTERVAL` cell as its months, days and nanoseconds, none of them normalised into another.
fn interval(text: &str) -> Result<IntervalMonthDayNano, String> {
    let wrong = || format!("`{text}` is not an INTERVAL");
    let parts: Vec<&str> = text.split(' ').collect();
    let [year_month, day, clock] = parts.as_slice() else {
        return Err(wrong());
    };
    let (negative_months, year_month) = signed(year_month);
    let (years, months) = year_month.split_once('-').ok_or_else(wrong)?;
    let months = unsigned(years).ok_or_else(wrong)? * MONTHS_PER_YEAR
        + unsigned(months).ok_or_else(wrong)?;
    let (negative_days, day) = signed(day);
    let days = unsigned(day).ok_or_else(wrong)?;
    let (negative_time, clock) = signed(clock);
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let [hours, minutes, seconds] = clock.split(':').collect::<Vec<_>>()[..] else {
        return Err(wrong());
    };
    if fraction.len() > INTERVAL_FRACTION_DIGITS
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(wrong());
    }
    let (micro_digits, nano_digits) = fraction.split_at(fraction.len().min(MICROSECOND_DIGITS));
    if nano_digits.bytes().any(|byte| byte != b'0') {
        return Err(format!(
            "`{text}` has a part below a microsecond, which no DuckDB interval holds"
        ));
    }
    let micros_of_second = unsigned(&format!(
        "{micro_digits:0<width$}",
        width = MICROSECOND_DIGITS
    ))
    .ok_or_else(wrong)?;
    let micros = ((unsigned(hours).ok_or_else(wrong)? * MINUTES_PER_HOUR
        + unsigned(minutes).ok_or_else(wrong)?)
        * SECONDS_PER_MINUTE
        + unsigned(seconds).ok_or_else(wrong)?)
    .checked_mul(MICROS_PER_SECOND)
    .and_then(|whole| whole.checked_add(micros_of_second))
    .and_then(|micros| micros.checked_mul(NANOS_PER_MICRO))
    .ok_or_else(|| format!("`{text}` has more nanoseconds than an Arrow interval holds"))?;
    let apply = |negative: bool, value: i64| if negative { -value } else { value };
    Ok(IntervalMonthDayNano::new(
        i32::try_from(apply(negative_months, months)).map_err(|_| wrong())?,
        i32::try_from(apply(negative_days, days)).map_err(|_| wrong())?,
        apply(negative_time, micros),
    ))
}

/// Whether `part` starts with a minus, and the rest.
fn signed(part: &str) -> (bool, &str) {
    part.strip_prefix('-')
        .map_or((false, part), |rest| (true, rest))
}

/// A non-empty run of decimal digits as a number.
fn unsigned(digits: &str) -> Option<i64> {
    match digits.is_empty() {
        true => None,
        false => digits.bytes().try_fold(0_i64, |total, byte| {
            byte.is_ascii_digit()
                .then(|| total.checked_mul(10)?.checked_add(i64::from(byte - b'0')))
                .flatten()
        }),
    }
}
