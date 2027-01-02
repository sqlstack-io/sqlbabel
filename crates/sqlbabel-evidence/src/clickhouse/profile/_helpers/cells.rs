//! ClickHouse results: each cell stored as the server's text, decoded by its canonical type.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, BooleanArray, Date32Array, Decimal128Array,
    Decimal256Array, Float32Array, Float64Array, IntervalMonthDayNanoArray, ListArray, MapArray,
    StringArray, StructArray, Time64MicrosecondArray, Time64NanosecondArray,
    TimestampMicrosecondArray, TimestampNanosecondArray,
};
use arrow::buffer::OffsetBuffer;
use arrow::compute::kernels::cast::{CastOptions, cast_with_options};
use arrow::datatypes::{
    DataType, Field, Fields, IntervalMonthDayNano, IntervalUnit, Schema, TimeUnit, i256,
};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::clickhouse::profile::_helpers::type_names::canonical_type;
use crate::clickhouse::profile::constants::{
    ARRAY_START, ARROW_UTC, CLOCK_COLONS, CLOCK_LENGTH, DATE_DASHES, DATE_LENGTH, DATE_TYPES,
    DATETIME_TYPE, DATETIME_ZONED_START, DATETIME64_START, DECIMAL_POINT, DECIMAL_START,
    FALSE_TEXT, FEBRUARY, FIXED_STRING_START, FLOAT_MARKS, HOURS_PER_DAY, INT128_TYPE,
    INTERVAL_FIELDS, INTERVAL_RECORDED_TYPE, INTERVAL_TUPLE_TYPE, ISO_TIME_START, ISO_UTC_END,
    MAP_PAIRS, MAX_DECIMAL_DIGITS, MICROS_PER_SECOND, MICROSECOND_DIGITS, MINUTES_PER_HOUR,
    NANOS_PER_MICRO, NANOSECOND_DIGITS, NOTHING_TYPE, NULLABLE_ELEMENT_START, SECONDS_PER_MINUTE,
    SPECIAL_FLOATS, TEXT_TYPES, TIME64_START, TRUE_TEXT, TUPLE_START, UINT128_DIGITS, UINT128_TYPE,
    UNNAMED_FIELD,
};
use crate::errors::EvidenceError;
use crate::results::models::ResultMetadata;

/// How a ClickHouse column's cells decode.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cells {
    /// Arrow's strict cast from text: the integers up to 64 bits.
    Cast(DataType),
    /// `Int128`, as a 38-digit decimal, which every value must fit.
    Int128,
    /// `UInt128`, as the 39-digit decimal DuckDB's UHUGEINT replays as, which holds every value.
    UInt128,
    /// `Float32`, digits as written or `inf`, `-inf` and `nan`.
    Float32,
    /// `Float64`, written the same way.
    Float64,
    /// A `Decimal(p,s)`, written without its trailing zeros.
    Decimal(u8, i8),
    /// `true` or `false`.
    Boolean,
    /// `Date` and `Date32`, `YYYY-MM-DD`.
    Date,
    /// `DateTime` and `DateTime64(p)`, written `YYYY-MM-DDThh:mm:ss` then exactly `digits` fraction digits and `Z`, wall time in the UTC session.
    Timestamp {
        /// The fraction digits of a second each cell has.
        digits: usize,
    },
    /// `DateTime('Z')` and `DateTime64(p, 'Z')` in another zone `Z`: written the same way as its instant in UTC, which it holds, `Z` only changing how it is shown.
    Instant {
        /// The fraction digits of a second each cell has.
        digits: usize,
    },
    /// `Time64(p)`, written `hh:mm:ss` then exactly `digits` fraction digits, within a day or at its end.
    Time {
        /// The fraction digits of a second each cell has.
        digits: usize,
    },
    /// Kept as ClickHouse's text: a string, or a value of a type no other kind reads, such as an `Array`, an `Int256` or a zoned `DateTime`, under its canonical name, which no DuckDB type equals, so it never compares equal.
    Text,
    /// `Nothing`: NULLs alone.
    Nothing,
    /// The `Tuple(months, days, micros)` of nullable `Int64`s the DuckDB writer holds an INTERVAL in, written as a JSON object whose integers may be quoted; all three NULL is a NULL interval.
    Interval,
    /// An unnamed `Tuple(T1, T2, ...)` of scalars other kinds read, written as a JSON array; DuckDB's unnamed STRUCT.
    Tuple(Vec<Cells>),
    /// Ordered key/value pairs, never a decoded JSON object.
    Map {
        types: String,
        key: Box<Cells>,
        value: Box<Cells>,
        nullable: bool,
    },
    /// `Array(T)` of a scalar `T` another kind reads: a JSON array whose elements are written as that kind's cells, strings quoted and other values bare.
    List(Box<Cells>),
}

/// A ClickHouse result's rows, each text column decoded by its canonical type, which the recorded column names.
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
    let canonical: Vec<String> = columns
        .iter()
        .map(|column| canonical_type(&column.type_name))
        .collect();
    let kinds: Vec<Cells> = match metadata.result_format.as_deref() {
        None => canonical.iter().map(|name| cells(name)).collect(),
        Some(MAP_PAIRS) => canonical
            .iter()
            .map(|name| map_kind(name))
            .collect::<Result<_, _>>()
            .map_err(invalid)?,
        Some(format) => {
            return Err(invalid(format!(
                "unsupported ClickHouse result format {format}"
            )));
        }
    };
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
        .zip(canonical)
        .zip(&kinds)
        .map(|((column, canonical), kind)| RecordedColumn {
            name: column.name.clone(),
            snowflake_type: match (kind, element(&canonical)) {
                (Cells::Map { types, .. }, _) => types.clone(),
                (Cells::List(_), Some(element)) => format!("ARRAY<{element}>"),
                (Cells::Interval, _) => INTERVAL_RECORDED_TYPE.to_owned(),
                (Cells::Tuple(_), _) => format!(
                    "STRUCT<{}>",
                    members(&canonical)
                        .unwrap_or_default()
                        .iter()
                        .enumerate()
                        .map(|(index, member)| format!("{UNNAMED_FIELD}{} {member}", index + 1))
                        .collect::<Vec<String>>()
                        .join(", ")
                ),
                _ => canonical,
            },
            sub_microsecond_checked: false,
        })
        .collect();
    Ok(RecordedResult {
        columns: recorded_columns,
        rows: ResultSet { schema, batches },
    })
}

/// `result` with each `binary` column's uppercase hex text read back as the bytes it spells.
pub(crate) fn hex_bytes(
    result: RecordedResult,
    binary: &[String],
) -> Result<RecordedResult, String> {
    if binary.is_empty() {
        return Ok(result);
    }
    let RecordedResult { columns, rows } = result;
    let hexed: Vec<bool> = columns
        .iter()
        .map(|column| binary.contains(&column.name))
        .collect();
    if hexed.iter().filter(|&&h| h).count() != binary.len() {
        return Err(format!(
            "expected the hex columns {binary:?} in the recording"
        ));
    }
    let fields: Vec<Field> = rows
        .schema
        .fields()
        .iter()
        .zip(&hexed)
        .map(|(field, &hex)| match hex {
            true => Field::new(field.name(), DataType::Binary, true),
            false => field.as_ref().clone(),
        })
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(hexed.len());
        for (array, &hex) in batch.columns().iter().zip(&hexed) {
            if !hex {
                arrays.push(Arc::clone(array));
                continue;
            }
            let texts = array
                .as_string_opt::<i32>()
                .ok_or_else(|| "a hex column is not stored as text".to_owned())?;
            let bytes = texts
                .iter()
                .map(|text| text.map(unhexed).transpose())
                .collect::<Result<BinaryArray, String>>()?;
            arrays.push(Arc::new(bytes));
        }
        batches.push(RecordBatch::try_new(Arc::clone(&schema), arrays).map_err(|e| e.to_string())?);
    }
    Ok(RecordedResult {
        columns,
        rows: ResultSet { schema, batches },
    })
}

/// The bytes an uppercase hex text spells, as ClickHouse's `hex` writes them.
fn unhexed(text: &str) -> Result<Vec<u8>, String> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(format!("`{text}` is not uppercase hex")),
    };
    if !text.len().is_multiple_of(2) {
        return Err(format!("`{text}` has an odd number of hex digits"));
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| Ok(digit(pair[0])? << 4 | digit(pair[1])?))
        .collect()
}

/// The canonical element type of the canonical array type `canonical`, its `Nullable` wrapper dropped.
fn element(canonical: &str) -> Option<&str> {
    let inner = arguments(canonical, ARRAY_START)?;
    Some(arguments(inner, NULLABLE_ELEMENT_START).unwrap_or(inner))
}

/// The canonical member types of the unnamed canonical tuple type `canonical`, their `Nullable` wrappers dropped; `None` for another type or a tuple whose members are named.
fn members(canonical: &str) -> Option<Vec<&str>> {
    let inner = arguments(canonical, TUPLE_START)?;
    let mut parts: Vec<&str> = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (index, character) in inner.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                parts.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    let parts: Vec<&str> = parts
        .into_iter()
        .map(|part| arguments(part, NULLABLE_ELEMENT_START).unwrap_or(part))
        .collect();
    let unnamed = parts
        .iter()
        .all(|part| TEXT_TYPES.contains(part) || !matches!(cells(part), Cells::Text));
    unnamed.then_some(parts)
}

/// How cells of the canonical type `canonical` decode; an array of decimals or 128-bit integers stays text, since its JSON elements would round through a double.
fn cells(canonical: &str) -> Cells {
    if let Some(parts) = members(canonical) {
        let kinds: Vec<Cells> = parts.into_iter().map(cells).collect();
        return match kinds.iter().any(|kind| {
            matches!(
                kind,
                Cells::List(_) | Cells::Tuple(_) | Cells::Interval | Cells::Nothing
            )
        }) {
            true => Cells::Text,
            false => Cells::Tuple(kinds),
        };
    }
    if let Some(inner) = element(canonical) {
        return match cells(inner) {
            Cells::List(_)
            | Cells::Nothing
            | Cells::Decimal(..)
            | Cells::Int128
            | Cells::UInt128 => Cells::Text,
            kind => Cells::List(Box::new(kind)),
        };
    }
    let cast = match canonical {
        "UINT8" => Some(DataType::UInt8),
        "UINT16" => Some(DataType::UInt16),
        "UINT32" => Some(DataType::UInt32),
        "UINT64" => Some(DataType::UInt64),
        "INT8" => Some(DataType::Int8),
        "INT16" => Some(DataType::Int16),
        "INT32" => Some(DataType::Int32),
        "INT64" => Some(DataType::Int64),
        _ => None,
    };
    if let Some(cast) = cast {
        return Cells::Cast(cast);
    }
    match canonical {
        INT128_TYPE => return Cells::Int128,
        UINT128_TYPE => return Cells::UInt128,
        "FLOAT32" => return Cells::Float32,
        "FLOAT64" => return Cells::Float64,
        "BOOL" => return Cells::Boolean,
        INTERVAL_TUPLE_TYPE => return Cells::Interval,
        DATETIME_TYPE => return Cells::Timestamp { digits: 0 },
        NOTHING_TYPE => return Cells::Nothing,
        _ => {}
    }
    if DATE_TYPES.contains(&canonical) {
        return Cells::Date;
    }
    if TEXT_TYPES.contains(&canonical) || arguments(canonical, FIXED_STRING_START).is_some() {
        return Cells::Text;
    }
    if let Some(Ok(digits)) = arguments(canonical, DATETIME64_START).map(str::parse::<usize>)
        && digits <= NANOSECOND_DIGITS
    {
        return Cells::Timestamp { digits };
    }
    if let Some(Ok(digits)) = arguments(canonical, TIME64_START).map(str::parse::<usize>)
        && digits <= NANOSECOND_DIGITS
    {
        return Cells::Time { digits };
    }
    if arguments(canonical, DATETIME_ZONED_START).is_some_and(zone) {
        return Cells::Instant { digits: 0 };
    }
    if let Some((Ok(digits), true)) = arguments(canonical, DATETIME64_START)
        .and_then(|arguments| arguments.split_once(','))
        .map(|(digits, quoted)| (digits.parse::<usize>(), zone(quoted)))
        && digits <= NANOSECOND_DIGITS
    {
        return Cells::Instant { digits };
    }
    let decimal = arguments(canonical, DECIMAL_START)
        .and_then(|arguments| arguments.split_once(','))
        .map(|(precision, scale)| (precision.parse::<u8>(), scale.parse::<i8>()));
    match decimal {
        Some((Ok(precision), Ok(scale)))
            if (1..=MAX_DECIMAL_DIGITS).contains(&precision)
                && scale >= 0
                && scale.unsigned_abs() <= precision =>
        {
            Cells::Decimal(precision, scale)
        }
        _ => Cells::Text,
    }
}

/// Whether `quoted` is a time zone as a canonical type writes it: non-empty text in single quotes.
fn zone(quoted: &str) -> bool {
    quoted
        .strip_prefix('\'')
        .and_then(|zone| zone.strip_suffix('\''))
        .is_some_and(|zone| !zone.is_empty() && !zone.contains('\''))
}

/// The arguments of `canonical` when it starts `start`, which ends before them, and ends with `)`.
fn arguments<'a>(canonical: &'a str, start: &str) -> Option<&'a str> {
    canonical.strip_prefix(start)?.strip_suffix(')')
}

fn data_type(kind: &Cells) -> DataType {
    match kind {
        Cells::Cast(data_type) => data_type.clone(),
        Cells::Int128 => DataType::Decimal128(MAX_DECIMAL_DIGITS, 0),
        Cells::UInt128 => DataType::Decimal256(UINT128_DIGITS, 0),
        Cells::Float32 => DataType::Float32,
        Cells::Float64 => DataType::Float64,
        Cells::Decimal(precision, scale) => DataType::Decimal128(*precision, *scale),
        Cells::Boolean => DataType::Boolean,
        Cells::Date => DataType::Date32,
        Cells::Timestamp { digits } => DataType::Timestamp(clock_unit(*digits).0, None),
        Cells::Instant { digits } => {
            DataType::Timestamp(clock_unit(*digits).0, Some(ARROW_UTC.into()))
        }
        Cells::Time { digits } => DataType::Time64(clock_unit(*digits).0),
        Cells::Interval => DataType::Interval(IntervalUnit::MonthDayNano),
        Cells::Text | Cells::Nothing => DataType::Utf8,
        Cells::List(kind) => DataType::List(Arc::new(Field::new("item", data_type(kind), true))),
        Cells::Tuple(kinds) => DataType::Struct(tuple_fields(kinds)),
        Cells::Map {
            key,
            value,
            nullable,
            ..
        } => DataType::Map(map_field(key, value, *nullable), false),
    }
}

fn decoded(array: &dyn Array, kind: &Cells) -> Result<ArrayRef, String> {
    let texts: &StringArray = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the column is not stored as text".to_owned())?;
    Ok(match kind {
        Cells::Cast(data_type) => strict_cast(texts, data_type)?,
        Cells::Int128 => decimal_array(each(texts, int128)?, MAX_DECIMAL_DIGITS, 0)?,
        Cells::UInt128 => Arc::new(
            each(texts, uint128)?
                .into_iter()
                .map(|value| value.map(unsigned_wide))
                .collect::<Decimal256Array>()
                .with_precision_and_scale(UINT128_DIGITS, 0)
                .map_err(|error| error.to_string())?,
        ),
        Cells::Float32 => Arc::new(Float32Array::from(each(texts, float32)?)),
        Cells::Float64 => Arc::new(Float64Array::from(each(texts, float64)?)),
        Cells::Decimal(precision, scale) => decimal_array(
            each(texts, |text| unscaled(text, *precision, *scale))?,
            *precision,
            *scale,
        )?,
        Cells::Boolean => Arc::new(each(texts, boolean)?.into_iter().collect::<BooleanArray>()),
        Cells::Date => Arc::new(Date32Array::from(each(texts, date_days)?)),
        Cells::Timestamp { digits } => timestamps(texts, *digits, None)?,
        Cells::Instant { digits } => timestamps(texts, *digits, Some(ARROW_UTC))?,
        Cells::Time { digits } => {
            let units = each(texts, |text| time_units(text, *digits))?;
            match clock_unit(*digits).0 {
                TimeUnit::Nanosecond => Arc::new(Time64NanosecondArray::from(units)),
                _ => Arc::new(Time64MicrosecondArray::from(units)),
            }
        }
        Cells::Interval => Arc::new(IntervalMonthDayNanoArray::from(
            each(texts, interval)?
                .into_iter()
                .map(Option::flatten)
                .collect::<Vec<_>>(),
        )),
        Cells::Text => Arc::new(texts.clone()),
        Cells::Nothing => match texts.null_count() == texts.len() {
            true => Arc::new(texts.clone()),
            false => return Err("a Nothing column holds a value".to_owned()),
        },
        Cells::List(kind) => list(texts, kind)?,
        Cells::Tuple(kinds) => tuple(texts, kinds)?,
        Cells::Map {
            key,
            value,
            nullable,
            ..
        } => map_pairs(texts, key, value, *nullable)?,
    })
}

/// Only the ordered transport can turn a top-level map into comparable evidence.
fn map_kind(name: &str) -> Result<Cells, String> {
    let Some(inner) = arguments(name, "MAP(") else {
        return Ok(cells(name));
    };
    let Some((key, value)) = inner.split_once(',') else {
        return Err(format!("invalid map type {name}"));
    };
    let wrapped = arguments(value, NULLABLE_ELEMENT_START);
    let value = wrapped.unwrap_or(value);
    let scalar = |ty: &str| match cells(ty) {
        kind @ Cells::Cast(_) => Ok(Box::new(kind)),
        Cells::Text if matches!(ty, "STRING") => Ok(Box::new(Cells::Text)),
        _ => Err(format!("unsupported map member {ty}")),
    };
    Ok(Cells::Map {
        types: format!("MAP<{key},{value}>"),
        key: scalar(key)?,
        value: scalar(value)?,
        nullable: wrapped.is_some(),
    })
}

fn map_field(key: &Cells, value: &Cells, nullable: bool) -> Arc<Field> {
    let fields = Fields::from(vec![
        Field::new("key", data_type(key), false),
        Field::new("value", data_type(value), nullable),
    ]);
    Arc::new(Field::new("entries", DataType::Struct(fields), false))
}

fn map_pairs(
    texts: &StringArray,
    key: &Cells,
    value: &Cells,
    nullable: bool,
) -> Result<ArrayRef, String> {
    let mut offsets = vec![0_i32];
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();
    for text in texts.iter() {
        let pairs: Vec<(String, Option<String>)> =
            serde_json::from_str(text.ok_or("NULL map")?).map_err(|error| error.to_string())?;
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (k, v) in pairs {
            if matches!(key, Cells::Cast(_)) && !k.parse::<i128>().is_ok_and(|n| n.to_string() == k)
            {
                return Err("noncanonical integer map key".to_owned());
            }
            if !seen.insert(k.clone()) || (!nullable && v.is_none()) {
                return Err("duplicate map key or unexpected NULL value".to_owned());
            }
            keys.push(k);
            values.push(v);
        }
        offsets.push(i32::try_from(keys.len()).map_err(|error| error.to_string())?);
    }
    let field = map_field(key, value, nullable);
    let DataType::Struct(fields) = field.data_type() else {
        return Err("invalid map fields".to_owned());
    };
    let columns = vec![
        decoded(&StringArray::from(keys), key)?,
        decoded(&StringArray::from_iter(values), value)?,
    ];
    let entries =
        StructArray::try_new(fields.clone(), columns, None).map_err(|error| error.to_string())?;
    Ok(Arc::new(
        MapArray::try_new(
            field,
            OffsetBuffer::new(offsets.into()),
            entries,
            None,
            false,
        )
        .map_err(|error| error.to_string())?,
    ))
}

/// The Arrow fields of an unnamed tuple's members, each named by its position as the comparator pairs DuckDB's unnamed fields.
fn tuple_fields(kinds: &[Cells]) -> Fields {
    kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            Field::new(
                format!("{UNNAMED_FIELD}{}", index + 1),
                data_type(kind),
                true,
            )
        })
        .collect()
}

/// Each cell's JSON array, its members decoded as `kinds`' cells; a NULL cell, as a Nullable tuple gives, is a NULL row.
fn tuple(texts: &StringArray, kinds: &[Cells]) -> Result<ArrayRef, String> {
    let mut columns: Vec<Vec<Option<String>>> = vec![Vec::with_capacity(texts.len()); kinds.len()];
    for text in texts.iter() {
        let Some(text) = text else {
            columns.iter_mut().for_each(|column| column.push(None));
            continue;
        };
        let values: Vec<serde_json::Value> = serde_json::from_str(text)
            .map_err(|error| format!("`{text}` is no JSON array: {error}"))?;
        if values.len() != kinds.len() {
            return Err(format!(
                "`{text}` has {} members, not {}",
                values.len(),
                kinds.len()
            ));
        }
        for (column, value) in columns.iter_mut().zip(values) {
            column.push(match value {
                serde_json::Value::Null => None,
                serde_json::Value::String(text) => Some(text),
                other => Some(other.to_string()),
            });
        }
    }
    let arrays = columns
        .into_iter()
        .zip(kinds)
        .map(|(column, kind)| decoded(&StringArray::from_iter(column), kind))
        .collect::<Result<Vec<ArrayRef>, String>>()?;
    Ok(Arc::new(
        StructArray::try_new(tuple_fields(kinds), arrays, texts.nulls().cloned())
            .map_err(|error| error.to_string())?,
    ))
}

/// Each cell's JSON array, its elements decoded as `kind`'s cells: a string element is its text, another its JSON.
fn list(texts: &StringArray, kind: &Cells) -> Result<ArrayRef, String> {
    let mut offsets: Vec<i32> = vec![0];
    let mut items: Vec<Option<String>> = Vec::new();
    for text in texts.iter() {
        if let Some(text) = text {
            let elements: Vec<serde_json::Value> = serde_json::from_str(text)
                .map_err(|error| format!("`{text}` is no JSON array: {error}"))?;
            items.extend(elements.into_iter().map(|value| match value {
                serde_json::Value::Null => None,
                serde_json::Value::String(text) => Some(text),
                other => Some(other.to_string()),
            }));
        }
        offsets.push(i32::try_from(items.len()).map_err(|error| error.to_string())?);
    }
    let field = Arc::new(Field::new("item", data_type(kind), true));
    let values = decoded(&StringArray::from_iter(items), kind)?;
    Ok(Arc::new(
        ListArray::try_new(
            field,
            OffsetBuffer::new(offsets.into()),
            values,
            texts.nulls().cloned(),
        )
        .map_err(|error| error.to_string())?,
    ))
}

fn decimal_array(values: Vec<Option<i128>>, precision: u8, scale: i8) -> Result<ArrayRef, String> {
    Ok(Arc::new(
        Decimal128Array::from(values)
            .with_precision_and_scale(precision, scale)
            .map_err(|error| error.to_string())?,
    ))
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

/// An interval tuple's JSON object: its months and days as 32-bit integers and its microseconds as nanoseconds, or `None` when all three are NULL.
fn interval(text: &str) -> Result<Option<IntervalMonthDayNano>, String> {
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text)
        .map_err(|error| format!("`{text}` is no JSON object: {error}"))?;
    if object.len() != INTERVAL_FIELDS.len()
        || INTERVAL_FIELDS.iter().any(|f| !object.contains_key(*f))
    {
        return Err(format!("`{text}` is no interval tuple"));
    }
    if object.values().all(serde_json::Value::is_null) {
        return Ok(None);
    }
    let [months, days, micros] = INTERVAL_FIELDS.map(|f| match &object[f] {
        serde_json::Value::String(quoted) => quoted
            .parse::<i64>()
            .map_err(|error| format!("`{text}` is no whole interval tuple: {error}")),
        other => other
            .as_i64()
            .ok_or_else(|| format!("`{text}` is no whole interval tuple")),
    });
    let (months, days, micros) = (months?, days?, micros?);
    Ok(Some(IntervalMonthDayNano::new(
        i32::try_from(months).map_err(|error| format!("`{text}`: {error}"))?,
        i32::try_from(days).map_err(|error| format!("`{text}`: {error}"))?,
        micros
            .checked_mul(NANOS_PER_MICRO)
            .ok_or_else(|| format!("`{text}` has more microseconds than nanoseconds hold"))?,
    )))
}

/// Whether `text` is a whole number as ClickHouse writes it: digits, a minus first.
fn whole_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// An `Int128` value, which must fit the 38 digits a decimal holds.
fn int128(text: &str) -> Result<i128, String> {
    let beyond = || format!("`{text}` is no Int128 a 38-digit decimal holds");
    if !whole_number(text) {
        return Err(beyond());
    }
    let value: i128 = text.parse().map_err(|_| beyond())?;
    let limit = 10_i128.pow(u32::from(MAX_DECIMAL_DIGITS));
    match value.unsigned_abs() < limit.unsigned_abs() {
        true => Ok(value),
        false => Err(beyond()),
    }
}

/// An unsigned 128-bit value as a 256-bit integer.
fn unsigned_wide(n: u128) -> i256 {
    i256::from_parts(n, 0)
}

/// A `UInt128` value's digits.
fn uint128(text: &str) -> Result<u128, String> {
    let unreadable = || format!("`{text}` is no UInt128");
    if !text.bytes().all(|b| b.is_ascii_digit()) || text.is_empty() {
        return Err(unreadable());
    }
    text.parse().map_err(|_| unreadable())
}

/// The special float `text` names, if it names one.
fn special_float(text: &str) -> Option<f64> {
    SPECIAL_FLOATS
        .iter()
        .find(|(spelling, _)| *spelling == text)
        .map(|(_, value)| *value)
}

/// Whether `text` is a finite float as ClickHouse writes it, or Python's `json.dumps` rewrites it: digits, a point and an exponent.
fn finite_float(text: &str) -> Result<&str, String> {
    let digits = text.trim_start_matches('-');
    match !digits.is_empty()
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || FLOAT_MARKS.contains(&b))
    {
        true => Ok(text),
        false => Err(format!("`{text}` is not a float value")),
    }
}

fn float64(text: &str) -> Result<f64, String> {
    if let Some(value) = special_float(text) {
        return Ok(value);
    }
    finite_float(text)?
        .parse::<f64>()
        .map_err(|error| format!("`{text}` is not a float value: {error}"))
}

fn float32(text: &str) -> Result<f32, String> {
    if let Some(value) = special_float(text) {
        return Ok(value as f32);
    }
    finite_float(text)?
        .parse::<f32>()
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

fn boolean(text: &str) -> Result<bool, String> {
    match text {
        TRUE_TEXT => Ok(true),
        FALSE_TEXT => Ok(false),
        other => Err(format!("`{other}` is not a boolean value")),
    }
}

/// Whether `text` is `length` bytes, digits but for `separator` at each of `at`.
fn shaped(text: &str, length: usize, (separator, at): (u8, &[usize])) -> bool {
    text.len() == length
        && text
            .bytes()
            .enumerate()
            .all(|(index, b)| match at.contains(&index) {
                true => b == separator,
                false => b.is_ascii_digit(),
            })
}

/// A `YYYY-MM-DD` date's days since 1970-01-01 in the proleptic Gregorian calendar.
fn date_days(text: &str) -> Result<i32, String> {
    let unreadable = || format!("`{text}` is not a date ClickHouse writes");
    if !shaped(text, DATE_LENGTH, (b'-', DATE_DASHES)) {
        return Err(unreadable());
    }
    let field =
        |range: std::ops::Range<usize>| text[range].parse::<i64>().map_err(|_| unreadable());
    let (year, month, day) = (field(0..4)?, field(5..7)?, field(8..10)?);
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

/// The Arrow unit a clock with `digits` fraction digits is held in, its fraction digits and its units per second: microseconds through six digits, nanoseconds past them.
fn clock_unit(digits: usize) -> (TimeUnit, usize, i64) {
    match digits > MICROSECOND_DIGITS {
        true => (
            TimeUnit::Nanosecond,
            NANOSECOND_DIGITS,
            MICROS_PER_SECOND * NANOS_PER_MICRO,
        ),
        false => (TimeUnit::Microsecond, MICROSECOND_DIGITS, MICROS_PER_SECOND),
    }
}

/// `DateTime64` cells with `digits` fraction digits as Arrow timestamps in their unit, in `zone` when given.
fn timestamps(texts: &StringArray, digits: usize, zone: Option<&str>) -> Result<ArrayRef, String> {
    let units = each(texts, |text| timestamp_units(text, digits))?;
    Ok(match clock_unit(digits).0 {
        TimeUnit::Nanosecond => {
            let array = TimestampNanosecondArray::from(units);
            match zone {
                Some(zone) => Arc::new(array.with_timezone(zone)),
                None => Arc::new(array),
            }
        }
        _ => {
            let array = TimestampMicrosecondArray::from(units);
            match zone {
                Some(zone) => Arc::new(array.with_timezone(zone)),
                None => Arc::new(array),
            }
        }
    })
}

/// A `Time64` cell's units since midnight in its `clock_unit`; DuckDB's TIME reaches `24:00:00`, the day's end, and nothing past it.
fn time_units(text: &str, digits: usize) -> Result<i64, String> {
    let unreadable =
        || format!("`{text}` is not a time of day ClickHouse writes with {digits} fraction digits");
    let (clock, fraction) = match digits {
        0 => (text, ""),
        _ => text.split_once(DECIMAL_POINT).ok_or_else(unreadable)?,
    };
    if !shaped(clock, CLOCK_LENGTH, (b':', CLOCK_COLONS))
        || fraction.len() != digits
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(unreadable());
    }
    let field =
        |range: std::ops::Range<usize>| clock[range].parse::<i64>().map_err(|_| unreadable());
    let (hour, minute, second) = (field(0..2)?, field(3..5)?, field(6..8)?);
    let (_, places, per_second) = clock_unit(digits);
    let part: i64 = format!("{fraction:0<places$}")
        .parse()
        .map_err(|_| unreadable())?;
    let units =
        ((hour * MINUTES_PER_HOUR + minute) * SECONDS_PER_MINUTE + second) * per_second + part;
    let day = HOURS_PER_DAY * MINUTES_PER_HOUR * SECONDS_PER_MINUTE * per_second;
    if minute >= MINUTES_PER_HOUR || second >= SECONDS_PER_MINUTE || units > day {
        return Err(unreadable());
    }
    Ok(units)
}

/// A `YYYY-MM-DDThh:mm:ssZ` instant in UTC with exactly `digits` fraction digits before the `Z`, as units of its `clock_unit` since 1970-01-01 00:00 UTC.
fn timestamp_units(text: &str, digits: usize) -> Result<i64, String> {
    let unreadable =
        || format!("`{text}` is not a timestamp ClickHouse writes with {digits} fraction digits");
    let (date, time) = text
        .strip_suffix(ISO_UTC_END)
        .and_then(|text| text.split_once(ISO_TIME_START))
        .ok_or_else(unreadable)?;
    let days = date_days(date).map_err(|_| unreadable())?;
    let (clock, fraction) = match digits {
        0 => (time, ""),
        _ => time.split_once(DECIMAL_POINT).ok_or_else(unreadable)?,
    };
    if !shaped(clock, CLOCK_LENGTH, (b':', CLOCK_COLONS))
        || fraction.len() != digits
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(unreadable());
    }
    let field =
        |range: std::ops::Range<usize>| clock[range].parse::<i64>().map_err(|_| unreadable());
    let (hour, minute, second) = (field(0..2)?, field(3..5)?, field(6..8)?);
    if hour >= HOURS_PER_DAY || minute >= MINUTES_PER_HOUR || second >= SECONDS_PER_MINUTE {
        return Err(unreadable());
    }
    let (_, places, per_second) = clock_unit(digits);
    let part: i64 = format!("{fraction:0<places$}")
        .parse()
        .map_err(|_| unreadable())?;
    let clock =
        ((hour * MINUTES_PER_HOUR + minute) * SECONDS_PER_MINUTE + second) * per_second + part;
    i64::from(days)
        .checked_mul(HOURS_PER_DAY * MINUTES_PER_HOUR * SECONDS_PER_MINUTE * per_second)
        .and_then(|day| day.checked_add(clock))
        .ok_or_else(unreadable)
}
