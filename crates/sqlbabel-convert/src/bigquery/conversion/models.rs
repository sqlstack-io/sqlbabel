//! BigQuery conversion results and the types conversion tracks.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

use crate::bigquery::conversion::constants::JSON_CAST_KEY;

/// The differences a caller accepts for one BigQuery script.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BigqueryOptions {
    /// Accept DuckDB's floating accumulation order.
    pub float_sum_any_order: bool,
    /// Accept DuckDB's choice of row order where the call specifies none.
    pub array_agg_any_order: bool,
    /// Accept the target order for string aggregation.
    pub listagg_any_order: bool,
    /// Use exact aggregates instead of BigQuery's sketch estimates.
    pub estimate: bool,
    /// Return the well-known text of a GEOGRAPHY result as VARCHAR.
    pub geography_as_text: bool,
    /// Accept DuckDB's printf rounding for floating-point conversions.
    pub float_format: bool,
}

/// A BigQuery type a converted value is known to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum BigqueryType {
    /// `BOOL`.
    Bool,
    /// `INT64`, a signed 64-bit integer.
    Int64,
    /// `FLOAT64`, an IEEE 754 double.
    Float64,
    /// `NUMERIC`, 38 digits with 9 after the point.
    Numeric,
    /// `STRING`, UTF-8 text.
    String,
    /// `BYTES`.
    Bytes,
    /// A bare `NULL`, which takes the type its context gives it and is INT64 alone.
    Null,
    /// `DATE`, a day of years 1 to 9999.
    Date,
    /// `DATETIME`, a date and a time of day to the microsecond, without a zone.
    Datetime,
    /// `TIME`, a time of day to the microsecond.
    Time,
    /// `TIMESTAMP`, an instant to the microsecond.
    Timestamp,
    /// `INTERVAL`, months, days and microseconds kept apart.
    Interval,
    /// `RANGE<DATE>`, written as a DuckDB struct of its bounds.
    RangeDate,
    /// `RANGE<DATETIME>`, written as a DuckDB struct of its bounds.
    RangeDatetime,
    /// `RANGE<TIMESTAMP>`, written as a DuckDB struct of its bounds.
    RangeTimestamp,
    /// `ARRAY<BOOL>`, a DuckDB list.
    ArrayBool,
    /// `ARRAY<INT64>`.
    ArrayInt64,
    /// `ARRAY<FLOAT64>`.
    ArrayFloat64,
    /// `ARRAY<NUMERIC>`.
    ArrayNumeric,
    /// `ARRAY<STRING>`.
    ArrayString,
    /// `ARRAY<BYTES>`.
    ArrayBytes,
    /// `ARRAY<DATE>`.
    ArrayDate,
    /// `ARRAY<TIMESTAMP>`.
    ArrayTimestamp,
    /// `ARRAY<RANGE<DATE>>`, a DuckDB list of range structs.
    ArrayRangeDate,
    /// `ARRAY<RANGE<DATETIME>>`.
    ArrayRangeDatetime,
    /// `ARRAY<RANGE<TIMESTAMP>>`.
    ArrayRangeTimestamp,
    /// `JSON`, a DuckDB JSON value holding BigQuery's canonical text of it.
    Json,
    /// A point carried internally as its well-known text, never a DuckDB spatial value.
    Geography,
    /// `ARRAY<JSON>`.
    ArrayJson,
    /// `STRUCT<...>`, a DuckDB struct whose fields are named `f1`, `f2` and on by position.
    Struct(&'static StructShape),
    /// An ordered array of rows from SELECT AS STRUCT.
    ArrayStruct(&'static StructShape),
}

/// A STRUCT type's fields in order and its names, interned once per distinct shape for the process.
#[derive(Debug, PartialEq, Eq, Hash, Serialize)]
pub struct StructShape {
    /// Each field's name, `None` where anonymous, and type.
    pub fields: Vec<(Option<String>, BigqueryType)>,
    /// The DuckDB type.
    #[serde(skip)]
    duckdb: String,
    /// The BigQuery type, as a result's schema spells it.
    #[serde(skip)]
    name: String,
    /// The DuckDB list type for this shape.
    #[serde(skip)]
    array_duckdb: String,
    /// The BigQuery array type for this shape.
    #[serde(skip)]
    array_name: String,
}

impl StructShape {
    /// The STRUCT type of `fields` in order.
    pub(crate) fn of(fields: Vec<(Option<String>, BigqueryType)>) -> BigqueryType {
        type Shapes = HashMap<Vec<(Option<String>, BigqueryType)>, &'static StructShape>;
        static SHAPES: OnceLock<Mutex<Shapes>> = OnceLock::new();
        let mut shapes = SHAPES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let shape: &'static StructShape = shapes.entry(fields.clone()).or_insert_with(|| {
            let duckdb: Vec<String> = (1..)
                .zip(&fields)
                .map(|(position, (_, data_type))| {
                    format!("f{position} {}", data_type.duckdb_name())
                })
                .collect();
            let name: Vec<String> = fields
                .iter()
                .map(|(name, data_type)| match name {
                    Some(name) => format!("{name} {}", data_type.name()),
                    None => data_type.name().to_owned(),
                })
                .collect();
            let duckdb = format!("STRUCT({})", duckdb.join(", "));
            let name = format!("STRUCT<{}>", name.join(", "));
            Box::leak(Box::new(StructShape {
                array_duckdb: format!("{duckdb}[]"),
                array_name: format!("ARRAY<{name}>"),
                duckdb,
                name,
                fields,
            }))
        });
        BigqueryType::Struct(shape)
    }
}

impl BigqueryType {
    /// The DuckDB type holding the same values.
    pub fn duckdb_name(self) -> &'static str {
        match self {
            Self::Bool => "BOOLEAN",
            Self::Int64 | Self::Null => "BIGINT",
            Self::Float64 => "DOUBLE",
            Self::Numeric => "DECIMAL(38, 9)",
            Self::String | Self::Geography => "VARCHAR",
            Self::Bytes => "BLOB",
            Self::Date => "DATE",
            Self::Datetime => "TIMESTAMP",
            Self::Time => "TIME",
            Self::Timestamp => "TIMESTAMPTZ",
            Self::Interval => "INTERVAL",
            Self::RangeDate => "STRUCT(lo DATE, hi DATE)",
            Self::RangeDatetime => "STRUCT(lo TIMESTAMP, hi TIMESTAMP)",
            Self::RangeTimestamp => "STRUCT(lo TIMESTAMPTZ, hi TIMESTAMPTZ)",
            Self::ArrayBool => "BOOLEAN[]",
            Self::ArrayInt64 => "BIGINT[]",
            Self::ArrayFloat64 => "DOUBLE[]",
            Self::ArrayNumeric => "DECIMAL(38, 9)[]",
            Self::ArrayString => "VARCHAR[]",
            Self::ArrayBytes => "BLOB[]",
            Self::ArrayDate => "DATE[]",
            Self::ArrayTimestamp => "TIMESTAMPTZ[]",
            Self::ArrayRangeDate => "STRUCT(lo DATE, hi DATE)[]",
            Self::ArrayRangeDatetime => "STRUCT(lo TIMESTAMP, hi TIMESTAMP)[]",
            Self::ArrayRangeTimestamp => "STRUCT(lo TIMESTAMPTZ, hi TIMESTAMPTZ)[]",
            Self::Json => "JSON",
            Self::ArrayJson => "JSON[]",
            Self::Struct(shape) => &shape.duckdb,
            Self::ArrayStruct(shape) => &shape.array_duckdb,
        }
    }

    /// The cast key a statement's constructs give a cast to the type, which links the type's form.
    pub fn cast_key(self) -> &'static str {
        match self {
            Self::String => "STRING",
            Self::Bytes => "VARBINARY",
            Self::Numeric => "DECIMAL",
            Self::RangeDate | Self::RangeDatetime | Self::RangeTimestamp => "UNKNOWN",
            Self::Json => JSON_CAST_KEY,
            Self::Geography => "GEOGRAPHY",
            Self::ArrayBool
            | Self::ArrayInt64
            | Self::ArrayFloat64
            | Self::ArrayNumeric
            | Self::ArrayString
            | Self::ArrayBytes
            | Self::ArrayDate
            | Self::ArrayTimestamp
            | Self::ArrayRangeDate
            | Self::ArrayRangeDatetime
            | Self::ArrayRangeTimestamp
            | Self::ArrayJson
            | Self::ArrayStruct(_) => "ARRAY",
            Self::Struct(_) => "OBJECT",
            other => other.duckdb_name(),
        }
    }

    /// The BigQuery name of the type, as a result's schema spells it; a bare NULL is INT64.
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "BOOL",
            Self::Int64 | Self::Null => "INT64",
            Self::Float64 => "FLOAT64",
            Self::Numeric => "NUMERIC",
            Self::String => "STRING",
            Self::Bytes => "BYTES",
            Self::Date => "DATE",
            Self::Datetime => "DATETIME",
            Self::Time => "TIME",
            Self::Timestamp => "TIMESTAMP",
            Self::Interval => "INTERVAL",
            Self::RangeDate => "RANGE<DATE>",
            Self::RangeDatetime => "RANGE<DATETIME>",
            Self::RangeTimestamp => "RANGE<TIMESTAMP>",
            Self::ArrayBool => "ARRAY<BOOL>",
            Self::ArrayInt64 => "ARRAY<INT64>",
            Self::ArrayFloat64 => "ARRAY<FLOAT64>",
            Self::ArrayNumeric => "ARRAY<NUMERIC>",
            Self::ArrayString => "ARRAY<STRING>",
            Self::ArrayBytes => "ARRAY<BYTES>",
            Self::ArrayDate => "ARRAY<DATE>",
            Self::ArrayTimestamp => "ARRAY<TIMESTAMP>",
            Self::ArrayRangeDate => "ARRAY<RANGE<DATE>>",
            Self::ArrayRangeDatetime => "ARRAY<RANGE<DATETIME>>",
            Self::ArrayRangeTimestamp => "ARRAY<RANGE<TIMESTAMP>>",
            Self::Json => "JSON",
            Self::Geography => "GEOGRAPHY",
            Self::ArrayJson => "ARRAY<JSON>",
            Self::Struct(shape) => &shape.name,
            Self::ArrayStruct(shape) => &shape.array_name,
        }
    }

    /// The type of a range's bounds; `None` for every type that is no range.
    pub fn range_element(self) -> Option<Self> {
        match self {
            Self::RangeDate => Some(Self::Date),
            Self::RangeDatetime => Some(Self::Datetime),
            Self::RangeTimestamp => Some(Self::Timestamp),
            _ => None,
        }
    }

    /// The type of an array's elements; `None` for every type that is no array.
    pub fn array_element(self) -> Option<Self> {
        match self {
            Self::ArrayBool => Some(Self::Bool),
            Self::ArrayInt64 => Some(Self::Int64),
            Self::ArrayFloat64 => Some(Self::Float64),
            Self::ArrayNumeric => Some(Self::Numeric),
            Self::ArrayString => Some(Self::String),
            Self::ArrayBytes => Some(Self::Bytes),
            Self::ArrayDate => Some(Self::Date),
            Self::ArrayTimestamp => Some(Self::Timestamp),
            Self::ArrayRangeDate => Some(Self::RangeDate),
            Self::ArrayRangeDatetime => Some(Self::RangeDatetime),
            Self::ArrayRangeTimestamp => Some(Self::RangeTimestamp),
            Self::ArrayJson => Some(Self::Json),
            Self::ArrayStruct(shape) => Some(Self::Struct(shape)),
            _ => None,
        }
    }

    /// The array of `element`; `None` for an element type no rule holds in an array.
    pub fn array_of(element: Self) -> Option<Self> {
        match element {
            Self::Bool => Some(Self::ArrayBool),
            Self::Int64 | Self::Null => Some(Self::ArrayInt64),
            Self::Float64 => Some(Self::ArrayFloat64),
            Self::Numeric => Some(Self::ArrayNumeric),
            Self::String => Some(Self::ArrayString),
            Self::Bytes => Some(Self::ArrayBytes),
            Self::Date => Some(Self::ArrayDate),
            Self::Timestamp => Some(Self::ArrayTimestamp),
            Self::RangeDate => Some(Self::ArrayRangeDate),
            Self::RangeDatetime => Some(Self::ArrayRangeDatetime),
            Self::RangeTimestamp => Some(Self::ArrayRangeTimestamp),
            Self::Json => Some(Self::ArrayJson),
            _ => None,
        }
    }

    /// Whether the type is a number: INT64, NUMERIC or FLOAT64.
    pub fn is_numeric(self) -> bool {
        matches!(self, Self::Int64 | Self::Numeric | Self::Float64)
    }
}

/// DuckDB SQL for one BigQuery statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The DuckDB SQL.
    pub sql: String,
    /// Each result column's name and BigQuery type.
    pub columns: Vec<(String, BigqueryType)>,
    /// The rules applied.
    pub provenance: Provenance,
}

/// One converted expression: its DuckDB SQL, its BigQuery type and its value when conversion knows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emitted {
    /// The DuckDB SQL, parenthesised wherever precedence could change its reading.
    pub(crate) sql: String,
    /// The BigQuery type.
    pub(crate) data_type: BigqueryType,
    /// The value, when the expression is a constant conversion computed.
    pub(crate) constant: Option<Constant>,
}

/// A value known when converting.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Constant {
    /// `NULL` of any type.
    Null,
    /// A BOOL.
    Bool(bool),
    /// An INT64.
    Int(i64),
    /// A FLOAT64.
    Float(f64),
    /// A NUMERIC, as its exact decimal text without exponent, such as `-1.25`.
    Numeric(String),
    /// A STRING.
    Text(String),
    /// BYTES.
    Bytes(Vec<u8>),
    /// A DATE, DATETIME, TIME or TIMESTAMP in its canonical text, such as `2016-07-30 12:34:56+00:00`.
    Temporal(String),
    /// An ARRAY of known elements.
    Array(Vec<Constant>),
    /// An INTERVAL's months, days and microseconds.
    Interval {
        /// Whole months.
        months: i64,
        /// Whole days.
        days: i64,
        /// Microseconds.
        micros: i64,
    },
    /// A RANGE's bounds in canonical text, `None` where unbounded.
    Range(Option<String>, Option<String>),
    /// A JSON value in BigQuery's canonical text.
    Json(String),
    /// A STRUCT of known fields, in order.
    Struct(Vec<Constant>),
}

/// One read of an effect case's state, as the case names it: a table's or view's rows, the default dataset's tables and views, or a relation's comments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectProbe {
    /// The catalogue facts read, `tables` or `comments`; absent to read the rows of `table`.
    pub catalogue: Option<String>,
    /// The table or view read, as `name` or `dataset.name`.
    pub table: Option<String>,
    /// The names the probe reads, which no BigQuery probe takes.
    pub names: Vec<String>,
}

/// An effect case converted: its setup, its statements and its probes as DuckDB SQL, and the rules used.
#[derive(Clone, Debug)]
pub struct ConvertedEffect {
    /// The setup, one DuckDB statement per source statement.
    pub setup: Vec<String>,
    /// The statements under test, one per source statement.
    pub statements: Vec<String>,
    /// The probes, one per source probe.
    pub probes: Vec<String>,
    /// The rules used.
    pub provenance: Provenance,
}
