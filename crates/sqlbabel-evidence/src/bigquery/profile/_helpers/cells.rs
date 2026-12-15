//! BigQuery results: each cell stored as the text the jobs API returns for it, decoded by its column's type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, Decimal128Array, Decimal256Array,
    Float64Array, Int64Array, IntervalMonthDayNanoArray, ListArray, StringArray, StructArray,
    TimestampMicrosecondArray,
};
use arrow::buffer::{NullBuffer, OffsetBuffer};
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{
    DataType, Field, Fields, IntervalMonthDayNano, IntervalUnit, Schema, TimeUnit, i256,
};
use arrow::record_batch::RecordBatch;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::bigquery::profile::constants::{
    ARRAY_START, BIGNUMERIC_TYPE, BOOL_TYPE, BYTES_TYPE, DATE_TYPE, DATETIME_TYPE, FALSE_TEXT,
    FLOAT64_TYPE, GEOGRAPHY_TYPE, INT64_TYPE, INTERVAL_FRACTION_DIGITS, INTERVAL_TYPE, JSON_TYPE,
    LIST_ITEM, MICROS_PER_SECOND, MICROSECOND_DIGITS, MINUTES_PER_HOUR, MONTHS_PER_YEAR,
    NANOS_PER_MICRO, NUMERIC_PRECISION, NUMERIC_SCALE, NUMERIC_TYPE, RANGE_CLOSE, RANGE_FIELDS,
    RANGE_OPEN, RANGE_SEPARATOR, RANGE_START, SECONDS_PER_MINUTE, SPECIAL_FLOATS, STRING_TYPE,
    STRUCT_START, TIME_TYPE, TIMESTAMP_TYPE, TRUE_TEXT, UNBOUNDED_TEXT, UTC_ZONE,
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
    /// A whole BIGNUMERIC returned by a direct integer projection.
    WideInteger,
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
    let kinds: Vec<Shape> = columns
        .iter()
        .map(|column| match column.type_name.as_str() {
            BIGNUMERIC_TYPE => Ok(Shape::Scalar(Cells::WideInteger)),
            name => shape(name),
        })
        .collect::<Result<_, _>>()
        .map_err(invalid)?;
    let fields: Vec<Field> = columns
        .iter()
        .zip(&kinds)
        .map(|(column, kind)| Field::new(&column.name, shape_type(kind), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(kinds.len());
        for ((array, kind), column) in batch.columns().iter().zip(&kinds).zip(columns) {
            let decoded = shaped(array.as_ref(), kind).map_err(|message| {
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
            snowflake_type: compared_type(&column.type_name),
            sub_microsecond_checked: false,
        })
        .collect();
    Ok(RecordedResult {
        columns: recorded_columns,
        rows: ResultSet { schema, batches },
    })
}

/// The type a recorded column compares as: each `RANGE<element>` as the struct of its bounds it decodes to, `STRUCT<lo element, hi element>`.
fn compared_type(type_name: &str) -> String {
    let mut compared = String::new();
    let mut rest = type_name;
    while let Some(at) = rest.find(RANGE_START) {
        let element_start = at + RANGE_START.len();
        let Some(length) = rest[element_start..].find('>') else {
            break;
        };
        let element = &rest[element_start..element_start + length];
        let [lo, hi] = RANGE_FIELDS;
        compared.push_str(&rest[..at]);
        compared.push_str(&format!("{STRUCT_START}{lo} {element}, {hi} {element}>"));
        rest = &rest[element_start + length + 1..];
    }
    compared.push_str(rest);
    compared
}

/// How a column's cells nest: a scalar, an array of one shape, or a struct of named fields.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shape {
    /// A scalar cell, decoded as its kind.
    Scalar(Cells),
    /// `ARRAY<element>`: the jobs API's list of `{"v": element}`.
    Array(Box<Shape>),
    /// `STRUCT<name type, ...>`: the jobs API's `{"f": [{"v": field}, ...]}`.
    Struct(Vec<(String, Shape)>),
    /// `RANGE<element>`: the jobs API's `[start, end)`, decoded as a struct of its bounds, NULL where unbounded.
    Range(Cells),
}

/// How cells of the recorded type `type_name` nest and decode, or why they cannot.
fn shape(type_name: &str) -> Result<Shape, String> {
    let inner = |start: &str| {
        type_name
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix('>'))
    };
    if let Some(element) = inner(ARRAY_START) {
        return Ok(Shape::Array(Box::new(shape(element)?)));
    }
    if let Some(element) = inner(RANGE_START) {
        return match cells(element)? {
            kind @ (Cells::Date | Cells::Datetime | Cells::Timestamp) => Ok(Shape::Range(kind)),
            _ => Err(format!("a RANGE of {element} is not a BigQuery type")),
        };
    }
    if let Some(members) = inner(STRUCT_START) {
        return top_level_parts(members)
            .into_iter()
            .map(|member| {
                let (name, member_type) = member
                    .split_once(' ')
                    .ok_or_else(|| format!("the struct field `{member}` names no type"))?;
                Ok((name.to_owned(), shape(member_type)?))
            })
            .collect::<Result<Vec<_>, String>>()
            .map(Shape::Struct);
    }
    cells(type_name).map(Shape::Scalar)
}

/// `text` split at the commas outside angle brackets, each part trimmed.
fn top_level_parts(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (index, character) in text.char_indices() {
        match character {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// The Arrow type cells of `shape` decode to.
fn shape_type(shape: &Shape) -> DataType {
    match shape {
        Shape::Scalar(kind) => data_type(*kind),
        Shape::Array(element) => {
            DataType::List(Arc::new(Field::new(LIST_ITEM, shape_type(element), true)))
        }
        Shape::Struct(members) => DataType::Struct(struct_fields(members)),
        Shape::Range(kind) => DataType::Struct(range_fields(*kind)),
    }
}

/// The Arrow fields of a range of `kind`: its start and its end.
fn range_fields(kind: Cells) -> Fields {
    RANGE_FIELDS
        .iter()
        .map(|name| Field::new(*name, data_type(kind), true))
        .collect()
}

/// The Arrow fields of a struct's `members`.
fn struct_fields(members: &[(String, Shape)]) -> Fields {
    members
        .iter()
        .map(|(name, member)| Field::new(name, shape_type(member), true))
        .collect()
}

/// The text cells of `array` decoded as `shape`: scalars directly, arrays and structs from the jobs API's JSON.
fn shaped(array: &dyn Array, shape: &Shape) -> Result<ArrayRef, String> {
    if let Shape::Scalar(kind) = shape {
        return decoded(array, *kind);
    }
    let texts = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the cells are not text".to_owned())?;
    if let Shape::Range(kind) = shape {
        return ranges(&texts.iter().collect::<Vec<_>>(), *kind);
    }
    let values: Vec<Option<Value>> = texts
        .iter()
        .map(|cell| cell.map(json_cell).transpose())
        .collect::<Result<_, _>>()?;
    nested(
        &values.iter().map(Option::as_ref).collect::<Vec<_>>(),
        shape,
    )
}

/// The jobs API's JSON of an array or struct cell.
fn json_cell(text: &str) -> Result<Value, String> {
    serde_json::from_str::<Value>(text)
        .map_err(|error| format!("`{text}` is not the jobs API's JSON: {error}"))
}

/// `values`, each a JSON value of the jobs API or NULL, decoded as `shape`.
fn nested(values: &[Option<&Value>], shape: &Shape) -> Result<ArrayRef, String> {
    match shape {
        Shape::Scalar(kind) => {
            let texts: StringArray = values
                .iter()
                .map(|value| match value {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(text)) => Ok(Some(text.as_str())),
                    Some(other) => Err(format!("`{other}` is not a scalar cell")),
                })
                .collect::<Result<_, String>>()?;
            decoded(&texts, *kind)
        }
        Shape::Array(element) => {
            let mut offsets: Vec<i32> = vec![0];
            let mut present: Vec<bool> = Vec::with_capacity(values.len());
            let mut elements: Vec<Option<&Value>> = Vec::new();
            for value in values {
                match value {
                    None | Some(Value::Null) => present.push(false),
                    Some(Value::Array(items)) => {
                        present.push(true);
                        elements.extend(items.iter().map(|item| wrapped(item, "v")));
                    }
                    Some(other) => return Err(format!("`{other}` is not an array cell")),
                }
                let end = i32::try_from(elements.len()).map_err(|error| error.to_string())?;
                offsets.push(end);
            }
            let field = Arc::new(Field::new(LIST_ITEM, shape_type(element), true));
            Ok(Arc::new(
                ListArray::try_new(
                    field,
                    OffsetBuffer::new(offsets.into()),
                    nested(&elements, element)?,
                    Some(NullBuffer::from(present)),
                )
                .map_err(|error| error.to_string())?,
            ))
        }
        Shape::Range(kind) => {
            let texts: Vec<Option<&str>> = values
                .iter()
                .map(|value| match value {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(text)) => Ok(Some(text.as_str())),
                    Some(other) => Err(format!("`{other}` is not a range cell")),
                })
                .collect::<Result<_, String>>()?;
            ranges(&texts, *kind)
        }
        Shape::Struct(members) => {
            let mut present: Vec<bool> = Vec::with_capacity(values.len());
            let mut columns: Vec<Vec<Option<&Value>>> = vec![Vec::new(); members.len()];
            for value in values {
                let row: Vec<Option<&Value>> = match value {
                    None | Some(Value::Null) => vec![None; members.len()],
                    Some(Value::Object(object)) => match object.get("f") {
                        Some(Value::Array(fields)) if fields.len() == members.len() => {
                            fields.iter().map(|field| wrapped(field, "v")).collect()
                        }
                        _ => return Err(format!("`{value:?}` holds no field per member")),
                    },
                    Some(other) => return Err(format!("`{other}` is not a struct cell")),
                };
                present.push(matches!(value, Some(Value::Object(_))));
                for (column, field) in columns.iter_mut().zip(row) {
                    column.push(field);
                }
            }
            let arrays: Vec<ArrayRef> = columns
                .iter()
                .zip(members)
                .map(|(column, (_, member))| nested(column, member))
                .collect::<Result<_, _>>()?;
            Ok(Arc::new(
                StructArray::try_new(
                    struct_fields(members),
                    arrays,
                    Some(NullBuffer::from(present)),
                )
                .map_err(|error| error.to_string())?,
            ))
        }
    }
}

/// Range cells, each `[start, end)` or NULL, as structs of their bounds decoded as `kind`, an `UNBOUNDED` bound NULL.
fn ranges(texts: &[Option<&str>], kind: Cells) -> Result<ArrayRef, String> {
    let mut bounds: [Vec<Option<&str>>; 2] = [Vec::new(), Vec::new()];
    for text in texts {
        let pair = match text {
            None => [None, None],
            Some(text) => {
                let (start, end) = text
                    .strip_prefix(RANGE_OPEN)
                    .and_then(|rest| rest.strip_suffix(RANGE_CLOSE))
                    .and_then(|rest| rest.split_once(RANGE_SEPARATOR))
                    .ok_or_else(|| format!("`{text}` is not a range"))?;
                [start, end].map(|bound| (bound != UNBOUNDED_TEXT).then_some(bound))
            }
        };
        for (column, bound) in bounds.iter_mut().zip(pair) {
            column.push(bound);
        }
    }
    let arrays: Vec<ArrayRef> = bounds
        .iter()
        .map(|column| decoded(&column.iter().copied().collect::<StringArray>(), kind))
        .collect::<Result<_, _>>()?;
    let present: Vec<bool> = texts.iter().map(Option::is_some).collect();
    Ok(Arc::new(
        StructArray::try_new(range_fields(kind), arrays, Some(NullBuffer::from(present)))
            .map_err(|error| error.to_string())?,
    ))
}

/// The value under `key` of the jobs API's wrapper `item`, as `{"v": value}`; NULL when absent.
fn wrapped<'a>(item: &'a Value, key: &str) -> Option<&'a Value> {
    item.get(key)
}

/// How cells of the recorded type `type_name` decode, or why they cannot: a type no DuckDB type equals.
fn cells(type_name: &str) -> Result<Cells, String> {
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
        STRING_TYPE | JSON_TYPE | GEOGRAPHY_TYPE => Ok(Cells::Text),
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
        Cells::WideInteger => DataType::Decimal256(39, 0),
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
        Cells::WideInteger => Arc::new(
            Decimal256Array::from(each(texts, wide_integer)?)
                .with_precision_and_scale(39, 0)
                .map_err(|error| error.to_string())?,
        ),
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

/// BigQuery's signed 256-bit significand has 38 fractional places.
fn wide_integer(text: &str) -> Result<i256, String> {
    let invalid = || format!("not a whole BIGNUMERIC: {text}");
    let value = text.parse::<i256>().map_err(|_| invalid())?;
    if value.to_string() != text
        || value
            .checked_mul(i256::from_i128(10_i128.pow(38)))
            .is_none()
    {
        return Err(invalid());
    }
    Ok(value)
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
