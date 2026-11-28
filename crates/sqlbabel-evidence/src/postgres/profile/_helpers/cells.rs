//! PostgreSQL results: each cell stored as the server's text output, decoded by its type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, Decimal128Array, Float32Array,
    Float64Array, StringArray, TimestampMicrosecondArray,
};
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::errors::EvidenceError;
use crate::postgres::profile::constants::{
    DECIMAL_POINT, FALSE_TEXT, MAX_DECIMAL_DIGITS, NUMERIC_START, NUMERIC_TYPE, SPECIAL_FLOATS,
    TEXT_TYPE_STARTS, TEXT_TYPES, TIMESTAMP_TYPES, TRUE_TEXT, UTC_OFFSET, UTC_ZONE,
};
use crate::results::models::ResultMetadata;

/// How a PostgreSQL column's cells decode.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cells {
    /// Arrow's strict cast from text: integers, dates and times.
    Cast(DataType),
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

/// The recorded rows of a PostgreSQL result, each text column decoded by its declared type; an
/// unconstrained `NUMERIC` column is named `NUMERIC(38,s)`, the decimal its values are read as.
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
        if kind == Cells::Numeric(None) {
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
                    format!("{NUMERIC_START}{precision},{scale})")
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
        "DATE" => Some(DataType::Date32),
        "TIME" => Some(DataType::Time64(TimeUnit::Microsecond)),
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
            let mut naive: Vec<Option<String>> = Vec::with_capacity(texts.len());
            for cell in texts {
                naive.push(cell.map(|text| clock_text(text, *zoned)).transpose()?);
            }
            let naive = StringArray::from(naive);
            let instants = strict_cast(&naive, &DataType::Timestamp(TimeUnit::Microsecond, None))?;
            let micros: &TimestampMicrosecondArray = instants.as_primitive();
            Arc::new(micros.clone().with_timezone_opt(zoned.then_some(UTC_ZONE)))
        }
        Cells::Text => Arc::new(texts.clone()),
    })
}

/// A timestamp's text without its UTC offset, failing on a value outside the plain years.
fn clock_text(text: &str, zoned: bool) -> Result<String, String> {
    let plain = match zoned {
        true => text.strip_suffix(UTC_OFFSET),
        false => Some(text),
    };
    match plain {
        Some(plain)
            if plain.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && !plain.contains(['B', '+']) =>
        {
            Ok(plain.to_owned())
        }
        _ => Err(format!(
            "`{text}` is not a timestamp written in UTC within the plain years"
        )),
    }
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
