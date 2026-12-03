//! PostgreSQL results: each cell stored as the server's text output, decoded by its type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, Date32Array, Decimal128Array,
    Float32Array, Float64Array, StringArray, Time64MicrosecondArray, TimestampMicrosecondArray,
};
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::errors::EvidenceError;
use crate::postgres::profile::constants::{
    BC_SUFFIX, CLOCK_FIELD_DIGITS, CLOCK_FIELDS, DECIMAL_POINT, END_OF_DAY_TEXT, FALSE_TEXT,
    FEBRUARY, HOURS_PER_DAY, INFINITE_TEXTS, MAX_DECIMAL_DIGITS, MICROS_PER_DAY,
    MICROSECOND_DIGITS, MINUTES_PER_HOUR, NUMERIC_START, NUMERIC_TYPE, SECONDS_PER_MINUTE,
    SPECIAL_FLOATS, TEXT_TYPE_STARTS, TEXT_TYPES, TIMESTAMP_TYPES, TRUE_TEXT,
    UNCONSTRAINED_NUMERIC_START, UTC_OFFSET, UTC_ZONE,
};
use crate::results::models::ResultMetadata;

/// How a PostgreSQL column's cells decode.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cells {
    /// Arrow's strict cast from text: integers.
    Cast(DataType),
    /// `DATE`, in any year PostgreSQL writes, `BC` before the year 1, or infinite.
    Date,
    /// `TIME`, which may be the end of the day.
    Time,
    /// `REAL`, whose text is the shortest that reads back exactly, or `NaN` and the infinities.
    Float32,
    /// `DOUBLE PRECISION`, written the same way.
    Float64,
    /// A `NUMERIC(p,s)`; with no precision, every value's own scale must fit 38 digits.
    Numeric(Option<(u8, i8)>),
    /// `t` or `f`.
    Boolean,
    /// `bytea` in hex: `\x` then two digits a byte.
    Bytea,
    /// A timestamp, written in UTC with `+00` when zoned.
    Timestamp {
        /// Whether the type is `TIMESTAMPTZ`.
        zoned: bool,
    },
    /// Kept as PostgreSQL's text output.
    Text,
}

/// A PostgreSQL result's rows, each text column decoded by its declared type, an unconstrained `NUMERIC` named `UNCONSTRAINED NUMERIC(38,s)`.
pub(crate) fn text_result(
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
    let mut kinds: Vec<Cells> = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        let mut kind = cells(&column.type_name).map_err(invalid)?;
        if matches!(kind, Cells::Numeric(_)) && !decimal_cells(rows, index) {
            kind = Cells::Text;
        } else if kind == Cells::Numeric(None) {
            kind = Cells::Numeric(Some((MAX_DECIMAL_DIGITS, widest_scale(rows, index))));
        }
        kinds.push(kind);
    }
    let fields: Vec<Field> = columns
        .iter()
        .zip(&kinds)
        .map(|(column, kind)| Field::new(&column.name, data_type(kind), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(kinds.len());
        for ((array, kind), column) in batch.columns().iter().zip(&kinds).zip(columns) {
            let decoded = decoded(array.as_ref(), kind).map_err(|message| {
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
        .zip(&kinds)
        .map(|(column, kind)| RecordedColumn {
            name: column.name.clone(),
            snowflake_type: match (column.type_name.as_str(), kind) {
                (NUMERIC_TYPE, Cells::Numeric(Some((precision, scale)))) => {
                    format!("{UNCONSTRAINED_NUMERIC_START}{precision},{scale})")
                }
                _ => column.type_name.clone(),
            },
            sub_microsecond_checked: false,
        })
        .collect();
    Ok(RecordedResult {
        columns: recorded_columns,
        rows: ResultSet { schema, batches },
    })
}

/// How cells of the recorded type `type_text` decode, or why they cannot.
fn cells(type_text: &str) -> Result<Cells, String> {
    let cast = match type_text {
        "INT2" => Some(DataType::Int16),
        "INT4" => Some(DataType::Int32),
        "INT8" => Some(DataType::Int64),
        _ => None,
    };
    if let Some(cast) = cast {
        return Ok(Cells::Cast(cast));
    }
    match type_text {
        "FLOAT4" => return Ok(Cells::Float32),
        "FLOAT8" => return Ok(Cells::Float64),
        "BOOL" => return Ok(Cells::Boolean),
        "BYTEA" => return Ok(Cells::Bytea),
        "DATE" => return Ok(Cells::Date),
        "TIME" => return Ok(Cells::Time),
        NUMERIC_TYPE => return Ok(Cells::Numeric(None)),
        _ => {}
    }
    if let Some((_, zoned)) = TIMESTAMP_TYPES.iter().find(|(name, _)| *name == type_text) {
        return Ok(Cells::Timestamp { zoned: *zoned });
    }
    if let Some(arguments) = type_text
        .strip_prefix(NUMERIC_START)
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let unreadable = || format!("unreadable numeric type {type_text}");
        let (precision, scale) = arguments.split_once(',').ok_or_else(unreadable)?;
        let precision: u8 = precision.parse().map_err(|_| unreadable())?;
        let scale: i8 = scale.parse().map_err(|_| unreadable())?;
        if precision > MAX_DECIMAL_DIGITS || scale < 0 || scale.unsigned_abs() > precision {
            return Err(format!(
                "{type_text} holds values a 38-digit decimal does not"
            ));
        }
        return Ok(Cells::Numeric(Some((precision, scale))));
    }
    if TEXT_TYPES.contains(&type_text)
        || TEXT_TYPE_STARTS
            .iter()
            .any(|start| type_text.starts_with(start))
    {
        return Ok(Cells::Text);
    }
    Err(format!("unknown PostgreSQL type {type_text}"))
}

/// Whether every value of column `index` is a decimal of at most 38 significant digits, which a 38-digit decimal holds; a `NUMERIC` column holding `NaN`, an infinity or a wider value is kept as PostgreSQL's text, which no DuckDB decimal is.
fn decimal_cells(rows: &ResultSet, index: usize) -> bool {
    rows.batches.iter().all(|batch| {
        batch
            .column(index)
            .as_string_opt::<i32>()
            .is_none_or(|texts| texts.iter().flatten().all(held_decimal))
    })
}

/// Whether `text` is a plain decimal, such as `-0012.50`, of at most 38 digits after its leading zeros.
fn held_decimal(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = unsigned.split_once(DECIMAL_POINT).unwrap_or((unsigned, ""));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (digits(whole) || digits(fraction))
        && (whole.is_empty() || digits(whole))
        && (fraction.is_empty() || digits(fraction))
        && whole.trim_start_matches('0').len() + fraction.len() <= usize::from(MAX_DECIMAL_DIGITS)
}

/// The most fraction digits any value of column `index` has.
fn widest_scale(rows: &ResultSet, index: usize) -> i8 {
    let mut widest = 0usize;
    for batch in &rows.batches {
        if let Some(texts) = batch.column(index).as_string_opt::<i32>() {
            for text in texts.iter().flatten() {
                let fraction = text.split_once(DECIMAL_POINT).map_or(0, |(_, f)| f.len());
                widest = widest.max(fraction);
            }
        }
    }
    i8::try_from(widest.min(usize::from(MAX_DECIMAL_DIGITS))).unwrap_or(0)
}

fn data_type(kind: &Cells) -> DataType {
    match kind {
        Cells::Cast(data_type) => data_type.clone(),
        Cells::Date => DataType::Date32,
        Cells::Time => DataType::Time64(TimeUnit::Microsecond),
        Cells::Float32 => DataType::Float32,
        Cells::Float64 => DataType::Float64,
        Cells::Numeric(Some((precision, scale))) => DataType::Decimal128(*precision, *scale),
        Cells::Numeric(None) => DataType::Decimal128(MAX_DECIMAL_DIGITS, 0),
        Cells::Boolean => DataType::Boolean,
        Cells::Bytea => DataType::Binary,
        Cells::Timestamp { zoned } => {
            DataType::Timestamp(TimeUnit::Microsecond, zoned.then(|| UTC_ZONE.into()))
        }
        Cells::Text => DataType::Utf8,
    }
}

fn decoded(array: &dyn Array, kind: &Cells) -> Result<ArrayRef, String> {
    let texts: &StringArray = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the column is not stored as text".to_owned())?;
    Ok(match kind {
        Cells::Cast(data_type) => strict_cast(texts, data_type)?,
        Cells::Date => Arc::new(Date32Array::from(each(texts, date_days)?)),
        Cells::Time => {
            let others = before_end_of_day(texts);
            let times = strict_cast(&others, &DataType::Time64(TimeUnit::Microsecond))?;
            let times: &Time64MicrosecondArray = times.as_primitive();
            Arc::new(
                times
                    .iter()
                    .zip(texts)
                    .map(|(time, text)| match text == Some(END_OF_DAY_TEXT) {
                        true => Some(MICROS_PER_DAY),
                        false => time,
                    })
                    .collect::<Time64MicrosecondArray>(),
            )
        }
        Cells::Float32 => Arc::new(Float32Array::from(each(texts, |text| {
            float(text).map(|value| match value.is_finite() {
                true => text.parse::<f32>().unwrap_or(f32::NAN),
                false => value as f32,
            })
        })?)),
        Cells::Float64 => Arc::new(Float64Array::from(each(texts, float)?)),
        Cells::Numeric(numeric) => {
            let (precision, scale) = numeric.unwrap_or((MAX_DECIMAL_DIGITS, 0));
            let values = each(texts, |text| unscaled(text, precision, scale))?;
            Arc::new(
                Decimal128Array::from(values)
                    .with_precision_and_scale(precision, scale)
                    .map_err(|error| error.to_string())?,
            )
        }
        Cells::Boolean => Arc::new(each(texts, boolean)?.into_iter().collect::<BooleanArray>()),
        Cells::Bytea => Arc::new(BinaryArray::from_iter(each(texts, bytea)?)),
        Cells::Timestamp { zoned } => {
            let micros = TimestampMicrosecondArray::from(each(texts, |text| {
                timestamp_micros(text, *zoned)
            })?);
            Arc::new(micros.with_timezone_opt(zoned.then_some(UTC_ZONE)))
        }
        Cells::Text => Arc::new(texts.clone()),
    })
}

/// Whether `text` is an infinite date or timestamp, and the later one; DuckDB holds them as its type's largest and negated largest value.
fn infinite(text: &str) -> Option<bool> {
    INFINITE_TEXTS
        .iter()
        .find(|(spelling, _)| *spelling == text)
        .map(|(_, later)| *later)
}

/// The text cells other than the end of the day, which Arrow's time cast does not read.
fn before_end_of_day(texts: &StringArray) -> StringArray {
    texts.iter().map(unless_end_of_day).collect()
}

/// A time's text cell, or none for the end of the day.
fn unless_end_of_day(cell: Option<&str>) -> Option<&str> {
    cell.filter(|text| *text != END_OF_DAY_TEXT)
}

/// A field of a date's text: one or more digits.
fn date_field(field: &str) -> Option<i64> {
    if field.is_empty() || !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let Ok(value) = field.parse::<i64>() else {
        return None;
    };
    Some(value)
}

/// A date's days since 1970-01-01 in the proleptic Gregorian calendar, the year before 1 being 0.
fn date_days(text: &str) -> Result<i32, String> {
    if let Some(later) = infinite(text) {
        return Ok(match later {
            true => i32::MAX,
            false => -i32::MAX,
        });
    }
    let unreadable = || format!("`{text}` is not a date PostgreSQL writes");
    let (written, before_christ) = match text.strip_suffix(BC_SUFFIX) {
        Some(written) => (written, true),
        None => (text, false),
    };
    let fields: Vec<i64> = written
        .split('-')
        .map(|field| date_field(field).ok_or_else(unreadable))
        .collect::<Result<_, _>>()?;
    let [year, month, day] = fields[..] else {
        return Err(unreadable());
    };
    if year == 0 {
        return Err(unreadable());
    }
    let year = match before_christ {
        true => 1 - year,
        false => year,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(unreadable()),
    };
    if !(1..=month_days).contains(&day) {
        return Err(unreadable());
    }
    let shifted = if month <= FEBRUARY { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    i32::try_from(era * 146_097 + day_of_era - 719_468).map_err(|_| unreadable())
}

/// A timestamp's microseconds since 1970-01-01 00:00 UTC: its date in any year PostgreSQL writes, `BC` last, a zoned one written in UTC.
fn timestamp_micros(text: &str, zoned: bool) -> Result<i64, String> {
    if let Some(later) = infinite(text) {
        return Ok(match later {
            true => i64::MAX,
            false => -i64::MAX,
        });
    }
    let unreadable = || format!("`{text}` is not a timestamp PostgreSQL writes in UTC");
    let (written, before_christ) = match text.strip_suffix(BC_SUFFIX) {
        Some(written) => (written, true),
        None => (text, false),
    };
    let written = match zoned {
        true => written.strip_suffix(UTC_OFFSET).ok_or_else(unreadable)?,
        false => written,
    };
    let (date, clock) = written.split_once(' ').ok_or_else(unreadable)?;
    let date = match before_christ {
        true => format!("{date}{BC_SUFFIX}"),
        false => date.to_owned(),
    };
    let days = date_days(&date).map_err(|_| unreadable())?;
    let (whole, fraction) = clock.split_once(DECIMAL_POINT).unwrap_or((clock, ""));
    let fields: Vec<&str> = whole.split(':').collect();
    let digits = |field: &str, length: usize| {
        field.len() == length && field.bytes().all(|b| b.is_ascii_digit())
    };
    if fields.len() != CLOCK_FIELDS
        || !fields.iter().all(|field| digits(field, CLOCK_FIELD_DIGITS))
        || (!fraction.is_empty() && !digits(fraction, fraction.len()))
        || fraction.len() > MICROSECOND_DIGITS
    {
        return Err(unreadable());
    }
    let field = |index: usize| fields[index].parse::<i64>().map_err(|_| unreadable());
    let (hour, minute, second) = (field(0)?, field(1)?, field(2)?);
    if hour >= HOURS_PER_DAY || minute >= MINUTES_PER_HOUR || second >= SECONDS_PER_MINUTE {
        return Err(unreadable());
    }
    let micro: i64 = format!("{fraction:0<6}")
        .parse()
        .map_err(|_| unreadable())?;
    let clock = ((hour * 60 + minute) * 60 + second) * 1_000_000 + micro;
    i64::from(days)
        .checked_mul(MICROS_PER_DAY)
        .and_then(|day| day.checked_add(clock))
        .ok_or_else(unreadable)
}

/// `text` as a DOUBLE: digits as written, or PostgreSQL's spelling of the special values.
fn float(text: &str) -> Result<f64, String> {
    if let Some((_, value)) = SPECIAL_FLOATS
        .iter()
        .find(|(spelling, _)| *spelling == text)
    {
        return Ok(*value);
    }
    let digits = text.trim_start_matches('-');
    if digits.is_empty()
        || !digits
            .bytes()
            .all(|b| b.is_ascii_digit() || b"e+-.".contains(&b))
    {
        return Err(format!("`{text}` is not a float value"));
    }
    text.parse::<f64>()
        .map_err(|error| format!("`{text}` is not a float value: {error}"))
}

/// The unscaled value of the decimal `text` at `scale`, failing beyond `precision` digits.
fn unscaled(text: &str, precision: u8, scale: i8) -> Result<i128, String> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once(DECIMAL_POINT).unwrap_or((digits, ""));
    let scale = usize::from(scale.unsigned_abs());
    let plain = !whole.is_empty()
        && whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
        && fraction.len() <= scale;
    let significant = whole.trim_start_matches('0').len() + scale;
    if !plain || significant > usize::from(precision) {
        return Err(format!(
            "`{text}` is not a decimal of at most {precision} digits and {scale} after the point"
        ));
    }
    let mut value: i128 = 0;
    for byte in whole
        .bytes()
        .chain(fraction.bytes())
        .chain(std::iter::repeat_n(b'0', scale - fraction.len()))
    {
        value = value * 10 + i128::from(byte - b'0');
    }
    Ok(if negative { -value } else { value })
}

/// `texts` cast to `data_type`, failing on any cell that does not parse.
fn strict_cast(texts: &StringArray, data_type: &DataType) -> Result<ArrayRef, String> {
    let options = CastOptions {
        safe: false,
        ..CastOptions::default()
    };
    cast_with_options(texts, data_type, &options).map_err(|error| error.to_string())
}

/// Each cell decoded by `decode`; NULL stays NULL.
fn each<T>(
    texts: &StringArray,
    decode: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<Option<T>>, String> {
    let mut values: Vec<Option<T>> = Vec::with_capacity(texts.len());
    for cell in texts {
        values.push(cell.map(&decode).transpose()?);
    }
    Ok(values)
}

fn boolean(text: &str) -> Result<bool, String> {
    match text {
        TRUE_TEXT => Ok(true),
        FALSE_TEXT => Ok(false),
        other => Err(format!("`{other}` is not a boolean value")),
    }
}

/// The bytes of `\x` hex text.
fn bytea(text: &str) -> Result<Vec<u8>, String> {
    let hex = text
        .strip_prefix("\\x")
        .filter(|hex| hex.len().is_multiple_of(2))
        .ok_or_else(|| format!("`{text}` is not bytea hex output"))?;
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).map_err(|e| format!("`{text}`: {e}")))
        .collect()
}
