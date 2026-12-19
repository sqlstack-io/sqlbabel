//! Databricks results: each cell stored as the text the warehouse returned, decoded by its type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, IntervalMonthDayNanoArray, ListArray,
    NullArray, StringArray, StructArray, TimestampMicrosecondArray, TimestampMillisecondArray,
};
use arrow::buffer::{NullBuffer, OffsetBuffer};
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{
    DataType, Field, IntervalMonthDayNano, IntervalUnit, Schema, TimeUnit,
    TimestampMicrosecondType, TimestampMillisecondType,
};
use arrow::record_batch::RecordBatch;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::databricks::profile::constants::{
    ARROW_STREAM, CENTURY_YEARS, CYCLE_YEARS, DECIMAL_POINT, DECIMAL_START, EXPANDED_YEAR_SIGNS,
    FALSE_TEXT, FEBRUARY, LAST_HOUR, LAST_MINUTE, LAST_SECOND, LEAP_YEARS, MICROSECOND_DIGITS,
    MINUS_YEAR_DIGITS, MINUS_YEAR_SIGN, MONTH_DAYS, MOST_YEAR_DIGITS, PLUS_YEAR_DIGITS,
    PLUS_YEAR_SIGN, TEXT_TYPE_STARTS, TIME_START, TRUE_TEXT, UTC_SUFFIX, UTC_ZONE,
};
use crate::errors::EvidenceError;
use crate::results::models::ResultMetadata;

fn records(
    texts: &StringArray,
    fields: &arrow::datatypes::Fields,
    kinds: &[Cells],
    item: Option<&Arc<Field>>,
) -> Result<ArrayRef, String> {
    let mut rows: Vec<Option<std::collections::BTreeMap<String, Option<String>>>> = Vec::new();
    let mut offsets = vec![0];
    for text in texts.iter() {
        if item.is_some() {
            if let Some(text) = text {
                let entries: Vec<_> =
                    serde_json::from_str(text).map_err(|error| error.to_string())?;
                rows.extend(entries);
            }
            offsets.push(i32::try_from(rows.len()).map_err(|error| error.to_string())?);
        } else {
            rows.push(
                text.map(serde_json::from_str)
                    .transpose()
                    .map_err(|error| error.to_string())?,
            );
        }
    }
    let validity = NullBuffer::from_iter(rows.iter().map(Option::is_some));
    let mut values = vec![Vec::new(); fields.len()];
    for mut row in rows {
        for (field, items) in fields.iter().zip(&mut values) {
            items.push(match &mut row {
                Some(row) => row
                    .remove(field.name())
                    .ok_or_else(|| format!("missing field {}", field.name()))?,
                None => None,
            });
        }
        if row.is_some_and(|r| !r.is_empty()) {
            return Err("unexpected struct fields".to_owned());
        }
    }
    let children = values
        .into_iter()
        .zip(kinds)
        .map(|(items, kind)| decoded(&StringArray::from_iter(items), kind))
        .collect::<Result<Vec<_>, _>>()?;
    let records: ArrayRef = Arc::new(
        StructArray::try_new(fields.clone(), children, Some(validity))
            .map_err(|e| e.to_string())?,
    );
    Ok(if let Some(item) = item {
        Arc::new(
            ListArray::try_new(
                item.clone(),
                OffsetBuffer::new(offsets.into()),
                records,
                texts.nulls().cloned(),
            )
            .map_err(|e| e.to_string())?,
        )
    } else {
        records
    })
}

/// The sign precedes the entire payload, including negative intervals shorter than a day.
fn interval(text: &str, qualifier: &str) -> Option<IntervalMonthDayNano> {
    let value = text
        .strip_prefix("INTERVAL '")?
        .strip_suffix(qualifier)?
        .strip_suffix("' ")?;
    let (sign, body) = value.strip_prefix('-').map_or((1_i64, value), |v| (-1, v));
    let unsigned = |s: &str| {
        if !s.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let Ok(value) = s.parse::<i64>() else {
            return None;
        };
        Some(value)
    };
    if matches!(qualifier, "YEAR TO MONTH") {
        const MONTHS_PER_YEAR: i64 = 12;
        let (years, months) = body.split_once('-')?;
        let months = unsigned(months)?;
        if months >= MONTHS_PER_YEAR {
            return None;
        }
        let total = unsigned(years)?
            .checked_mul(MONTHS_PER_YEAR)?
            .checked_add(months)?;
        let Ok(months) = i32::try_from(sign * total) else {
            return None;
        };
        return Some(IntervalMonthDayNano::new(months, 0, 0));
    }
    let (days, time) = body.split_once(' ')?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let [h, m, s] = clock.split(':').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (h, m, s) = (unsigned(h)?, unsigned(m)?, unsigned(s)?);
    if h > LAST_HOUR
        || m > LAST_MINUTE
        || s > LAST_SECOND
        || fraction.len() > usize::from(MICROSECOND_DIGITS)
        || time.ends_with('.')
    {
        return None;
    }
    let micros = ((h * 60 + m) * 60 + s) * 1_000_000 + unsigned(&format!("{fraction:0<6}"))?;
    let Ok(days) = i32::try_from(sign * unsigned(days)?) else {
        return None;
    };
    Some(IntervalMonthDayNano::new(0, days, sign * micros * 1000))
}

/// DuckDB returns native intervals, lists and records. Forward comparisons still use rendered text.
pub(crate) fn decode_nested(mut result: RecordedResult) -> Result<RecordedResult, String> {
    for (index, column) in result.columns.iter_mut().enumerate() {
        if let Some(qualifier @ ("DAY TO SECOND" | "YEAR TO MONTH")) =
            column.snowflake_type.strip_prefix("INTERVAL ")
        {
            let mut fields = result.rows.schema.fields().to_vec();
            fields[index] = Arc::new(Field::new(
                &column.name,
                DataType::Interval(IntervalUnit::MonthDayNano),
                true,
            ));
            let schema = Arc::new(Schema::new(fields));
            for batch in &mut result.rows.batches {
                let mut arrays = batch.columns().to_vec();
                let values = each(arrays[index].as_string::<i32>(), |text| {
                    interval(text, qualifier)
                        .ok_or_else(|| format!("invalid {}: {text}", column.snowflake_type))
                })?;
                arrays[index] = Arc::new(IntervalMonthDayNanoArray::from(values));
                *batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|e| e.to_string())?;
            }
            result.rows.schema = schema;
            continue;
        }
        let element = column
            .snowflake_type
            .strip_prefix("ARRAY<")
            .and_then(|s| s.strip_suffix('>'));
        if let Some(members) = element
            .unwrap_or(&column.snowflake_type)
            .strip_prefix("STRUCT<")
            .and_then(|s| s.strip_suffix('>'))
        {
            let mut kinds: Vec<Cells> = Vec::new();
            let mut names: Vec<String> = Vec::new();
            let mut fields: Vec<Field> = Vec::new();
            for member in members.split(", ") {
                let (name, ty) = member
                    .split_once(": ")
                    .ok_or_else(|| format!("invalid struct member {member}"))?;
                let ty = ty.strip_suffix(" NOT NULL").unwrap_or(ty);
                if name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || !(matches!(ty, "STRING" | "INT" | "BIGINT" | "BOOLEAN" | "DOUBLE")
                        || ty.starts_with(DECIMAL_START))
                {
                    return Err(format!("unsupported struct member {member}"));
                }
                let kind = cells(ty, TimeUnit::Millisecond)?;
                fields.push(Field::new(name, data_type(&kind), true));
                kinds.push(kind);
                names.push(format!("{name} {ty}"));
            }
            let fields: arrow::datatypes::Fields = fields.into();
            let mut schema = result.rows.schema.fields().to_vec();
            let record = DataType::Struct(fields.clone());
            let item = element.map(|_| Arc::new(Field::new("item", record.clone(), true)));
            let ty = item.clone().map_or(record, DataType::List);
            schema[index] = Arc::new(Field::new(&column.name, ty, true));
            let schema = Arc::new(Schema::new(schema));
            for batch in &mut result.rows.batches {
                let mut arrays = batch.columns().to_vec();
                let texts = arrays[index].as_string::<i32>();
                arrays[index] = records(texts, &fields, &kinds, item.as_ref())?;
                *batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|e| e.to_string())?;
            }
            result.rows.schema = schema;
            let name = format!("STRUCT<{}>", names.join(", "));
            column.snowflake_type = if item.is_some() {
                format!("ARRAY<{name}>")
            } else {
                name
            };
            continue;
        }
        let kind = match column.snowflake_type.as_str() {
            "ARRAY<INT>" => Cells::Cast(DataType::Int32),
            "ARRAY<BIGINT>" => Cells::Cast(DataType::Int64),
            "ARRAY<DOUBLE>" => Cells::Cast(DataType::Float64),
            "ARRAY<BOOLEAN>" => Cells::Boolean,
            "ARRAY<STRING>" => Cells::Text,
            _ => continue,
        };
        let item = Arc::new(Field::new("item", data_type(&kind), true));
        let mut fields = result.rows.schema.fields().to_vec();
        fields[index] = Arc::new(Field::new(&column.name, DataType::List(item.clone()), true));
        let schema = Arc::new(Schema::new(fields));
        for batch in &mut result.rows.batches {
            let mut arrays = batch.columns().to_vec();
            let texts = arrays[index].as_string::<i32>();
            let mut offsets = vec![0];
            let mut items: Vec<Option<String>> = Vec::new();
            for text in texts.iter() {
                if let Some(text) = text {
                    let elements: Vec<Option<String>> =
                        serde_json::from_str(text).map_err(|error| error.to_string())?;
                    items.extend(elements);
                }
                offsets.push(i32::try_from(items.len()).map_err(|error| error.to_string())?);
            }
            let list = ListArray::try_new(
                item.clone(),
                OffsetBuffer::new(offsets.into()),
                decoded(&StringArray::from_iter(items), &kind)?,
                texts.nulls().cloned(),
            )
            .map_err(|error| error.to_string())?;
            arrays[index] = Arc::new(list);
            *batch =
                RecordBatch::try_new(schema.clone(), arrays).map_err(|error| error.to_string())?;
        }
        result.rows.schema = schema;
    }
    Ok(result)
}

/// How a Databricks column's cells decode.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cells {
    /// Arrow's strict cast from text: integers, floats, dates and times.
    Cast(DataType),
    /// A decimal, its text holding no more fraction digits than its scale.
    Decimal(u8, i8),
    /// `true` or `false`.
    Boolean,
    /// Base64.
    Binary,
    /// A zoned value is UTC and its text ends in `Z`, a naive one's never does.
    Timestamp {
        /// Whether the type is `TIMESTAMP` rather than `TIMESTAMP_NTZ`.
        zoned: bool,
        /// Milliseconds for `JSON_ARRAY` text, microseconds for cells decoded from Arrow.
        unit: TimeUnit,
    },
    /// Only NULLs.
    Void,
    /// Kept as Databricks's text rendering: strings, and nested, interval and spatial values.
    Text,
}

/// The recorded rows of a Databricks result, each text column decoded by its declared type.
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
    let unit = match metadata.result_format.as_deref() {
        None => TimeUnit::Millisecond,
        Some(ARROW_STREAM) => TimeUnit::Microsecond,
        Some(other) => return Err(invalid(format!("unknown result format {other}"))),
    };
    let mut kinds: Vec<Cells> = Vec::with_capacity(columns.len());
    let mut fields: Vec<Field> = Vec::with_capacity(columns.len());
    for column in columns {
        let kind = cells(&column.type_name, unit).map_err(invalid)?;
        fields.push(Field::new(&column.name, data_type(&kind), true));
        kinds.push(kind);
    }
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

/// How cells of the Databricks type `type_text` decode, timestamps in `unit`, or why they cannot.
fn cells(type_text: &str, unit: TimeUnit) -> Result<Cells, String> {
    let cast = match type_text {
        "TINYINT" => Some(DataType::Int8),
        "SMALLINT" => Some(DataType::Int16),
        "INT" => Some(DataType::Int32),
        "BIGINT" => Some(DataType::Int64),
        "FLOAT" => Some(DataType::Float32),
        "DOUBLE" => Some(DataType::Float64),
        "DATE" => Some(DataType::Date32),
        "TIME" => Some(DataType::Time64(TimeUnit::Microsecond)),
        _ => None,
    };
    if let Some(cast) = cast {
        return Ok(Cells::Cast(cast));
    }
    match type_text {
        "BOOLEAN" => return Ok(Cells::Boolean),
        "BINARY" => return Ok(Cells::Binary),
        "TIMESTAMP" => return Ok(Cells::Timestamp { zoned: true, unit }),
        "TIMESTAMP_NTZ" => return Ok(Cells::Timestamp { zoned: false, unit }),
        "VOID" => return Ok(Cells::Void),
        _ => {}
    }
    if let Some(arguments) = type_text
        .strip_prefix(DECIMAL_START)
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let unreadable = || format!("unreadable decimal type {type_text}");
        let (precision, scale) = arguments.split_once(',').ok_or_else(unreadable)?;
        let precision: u8 = precision.parse().map_err(|_| unreadable())?;
        let scale: i8 = scale.parse().map_err(|_| unreadable())?;
        return Ok(Cells::Decimal(precision, scale));
    }
    if let Some(precision) = type_text
        .strip_prefix(TIME_START)
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let precision: u8 = precision
            .parse()
            .map_err(|_| format!("unreadable time type {type_text}"))?;
        if precision > MICROSECOND_DIGITS {
            return Err(format!("{type_text} holds digits a microsecond does not"));
        }
        return Ok(Cells::Cast(DataType::Time64(TimeUnit::Microsecond)));
    }
    if TEXT_TYPE_STARTS
        .iter()
        .any(|start| type_text.starts_with(start))
    {
        return Ok(Cells::Text);
    }
    Err(format!("unknown Databricks type {type_text}"))
}

fn data_type(kind: &Cells) -> DataType {
    match kind {
        Cells::Cast(data_type) => data_type.clone(),
        Cells::Decimal(precision, scale) => DataType::Decimal128(*precision, *scale),
        Cells::Boolean => DataType::Boolean,
        Cells::Binary => DataType::Binary,
        Cells::Timestamp { zoned, unit } => {
            DataType::Timestamp(*unit, zoned.then(|| UTC_ZONE.into()))
        }
        Cells::Void => DataType::Null,
        Cells::Text => DataType::Utf8,
    }
}

fn decoded(array: &dyn Array, kind: &Cells) -> Result<ArrayRef, String> {
    let texts: &StringArray = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the column is not stored as text".to_owned())?;
    Ok(match kind {
        Cells::Cast(data_type) => strict_cast(texts, data_type)?,
        Cells::Decimal(_, scale) => {
            for text in texts.iter().flatten() {
                exact_decimal(text, *scale)?;
            }
            strict_cast(texts, &data_type(kind))?
        }
        Cells::Boolean => Arc::new(each(texts, boolean)?.into_iter().collect::<BooleanArray>()),
        Cells::Binary => {
            let bytes = each(texts, |text| {
                STANDARD
                    .decode(text)
                    .map_err(|error| format!("`{text}` is not base64: {error}"))
            })?;
            Arc::new(BinaryArray::from_iter(bytes))
        }
        Cells::Timestamp { zoned, unit } => {
            for text in texts.iter().flatten() {
                if text.ends_with(UTC_SUFFIX) != *zoned {
                    return Err(format!("`{text}` is not written as the type's values are"));
                }
            }
            let instants = instants(texts, *unit)?;
            match unit {
                TimeUnit::Millisecond => {
                    let ticks: &TimestampMillisecondArray = instants.as_primitive();
                    Arc::new(ticks.clone().with_timezone_opt(zoned.then_some(UTC_ZONE)))
                }
                _ => {
                    let ticks: &TimestampMicrosecondArray = instants.as_primitive();
                    Arc::new(ticks.clone().with_timezone_opt(zoned.then_some(UTC_ZONE)))
                }
            }
        }
        Cells::Void => {
            if texts.null_count() != texts.len() {
                return Err("a VOID column holds a value".to_owned());
            }
            Arc::new(NullArray::new(texts.len()))
        }
        Cells::Text => Arc::new(texts.clone()),
    })
}

/// Instants written as text, in ticks of `unit`: Arrow's strict cast, or, for a year written with a sign and more than four digits as Databricks writes years past 9999, the instant read here, as Arrow's parser reads four-digit years only.
fn instants(texts: &StringArray, unit: TimeUnit) -> Result<ArrayRef, String> {
    if !texts
        .iter()
        .flatten()
        .any(|text| text.starts_with(EXPANDED_YEAR_SIGNS))
    {
        return strict_cast(texts, &DataType::Timestamp(unit, None));
    }
    let ticks: Vec<Option<i64>> =
        each(texts, |text| match text.starts_with(EXPANDED_YEAR_SIGNS) {
            true => expanded_instant(text, unit),
            false => {
                let one = strict_cast(
                    &StringArray::from(vec![text]),
                    &DataType::Timestamp(unit, None),
                )?;
                Ok(match unit {
                    TimeUnit::Millisecond => {
                        one.as_primitive::<TimestampMillisecondType>().value(0)
                    }
                    _ => one.as_primitive::<TimestampMicrosecondType>().value(0),
                })
            }
        })?;
    Ok(match unit {
        TimeUnit::Millisecond => Arc::new(TimestampMillisecondArray::from(ticks)),
        _ => Arc::new(TimestampMicrosecondArray::from(ticks)),
    })
}

/// The ticks of `unit` since 1970 of an instant such as `+287168-08-24T16:00:00.000Z`: a signed year, then month, day and time of day as usual.
fn expanded_instant(text: &str, unit: TimeUnit) -> Result<i64, String> {
    let unreadable = || format!("`{text}` is no instant");
    let number = |digits: &str| match !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        true => digits.parse::<i64>().map_err(|_| unreadable()),
        false => Err(unreadable()),
    };
    let (sign, rest) = text.split_at(1);
    let (date, time) = rest.split_once('T').ok_or_else(unreadable)?;
    let time = time.strip_suffix(UTC_SUFFIX).unwrap_or(time);
    let [year, month, day] = date.splitn(3, '-').collect::<Vec<_>>()[..] else {
        return Err(unreadable());
    };
    let [hour, minute, second] = time.splitn(3, ':').collect::<Vec<_>>()[..] else {
        return Err(unreadable());
    };
    let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
    let fewest = match sign == PLUS_YEAR_SIGN {
        true => PLUS_YEAR_DIGITS,
        false => MINUS_YEAR_DIGITS,
    };
    if !(fewest..=MOST_YEAR_DIGITS).contains(&year.len()) {
        return Err(unreadable());
    }
    let year = number(year)? * if sign == MINUS_YEAR_SIGN { -1 } else { 1 };
    let (month, day, hour, minute, second) = (
        number(month)?,
        number(day)?,
        number(hour)?,
        number(minute)?,
        number(second)?,
    );
    if !(1..=12).contains(&month)
        || !(1..=month_days(year, month)).contains(&day)
        || hour > LAST_HOUR
        || minute > LAST_MINUTE
        || second > LAST_SECOND
        || fraction.len() > usize::from(MICROSECOND_DIGITS)
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(unreadable());
    }
    let micros_of_fraction = number(&format!("{fraction:0<6}"))?;
    let micros = days_since_1970(year, month, day)
        .checked_mul(86_400)
        .and_then(|seconds| seconds.checked_add(hour * 3_600 + minute * 60 + second))
        .and_then(|seconds| seconds.checked_mul(1_000_000))
        .and_then(|micros| micros.checked_add(micros_of_fraction))
        .ok_or_else(|| format!("`{text}` is outside the instants a timestamp holds"))?;
    match unit {
        TimeUnit::Millisecond if micros % 1_000 != 0 => {
            Err(format!("`{text}` holds digits a millisecond does not"))
        }
        TimeUnit::Millisecond => Ok(micros / 1_000),
        _ => Ok(micros),
    }
}

/// The days of `month`, from 1 to 12, in `year` of the proleptic Gregorian calendar.
fn month_days(year: i64, month: i64) -> i64 {
    let leap = year.rem_euclid(LEAP_YEARS) == 0
        && (year.rem_euclid(CENTURY_YEARS) != 0 || year.rem_euclid(CYCLE_YEARS) == 0);
    let days = MONTH_DAYS
        .iter()
        .zip(1..)
        .find_map(|(days, number)| (number == month).then_some(*days))
        .unwrap_or_default();
    days + i64::from(month == FEBRUARY && leap)
}

/// The days from 1970-01-01 to a day of the proleptic Gregorian calendar, any year.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= FEBRUARY { year - 1 } else { year };
    let era = year.div_euclid(CYCLE_YEARS);
    let year_of_era = year.rem_euclid(CYCLE_YEARS);
    let day_of_year = (153 * (month + if month > FEBRUARY { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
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
        other => Err(format!("`{other}` is not a BOOLEAN value")),
    }
}

/// Count every fractional place before Arrow casts, including the shift in small values like `1E-9`.
fn exact_decimal(text: &str, scale: i8) -> Result<(), String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (digits, shift) = match digits.split_once("E-") {
        Some((mantissa, exponent)) if exponent.bytes().all(|b| b.is_ascii_digit()) => {
            let places = exponent
                .parse::<usize>()
                .map_err(|error| format!("`{text}` is not a decimal of scale {scale}: {error}"))?;
            (mantissa, places)
        }
        _ => (digits, 0),
    };
    let (whole, fraction) = digits.split_once(DECIMAL_POINT).unwrap_or((digits, ""));
    let plain = !whole.is_empty()
        && whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit());
    let fits = shift
        .checked_add(fraction.len())
        .is_some_and(|places| usize::try_from(scale).is_ok_and(|scale| places <= scale));
    match plain && fits {
        true => Ok(()),
        false => Err(format!("`{text}` is not a decimal of scale {scale}")),
    }
}
