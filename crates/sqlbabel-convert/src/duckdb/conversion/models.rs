//! DuckDB conversion results and the types conversion tracks.

use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

/// A DuckDB type a converted value is known to have, among those BigQuery holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DuckdbType {
    /// `BOOLEAN`.
    Boolean,
    /// A signed integer of `bits` bits: 8, 16, 32 or 64.
    Signed {
        /// Its width.
        bits: u8,
    },
    /// An unsigned integer of `bits` bits: 8, 16, 32 or 64.
    Unsigned {
        /// Its width.
        bits: u8,
    },
    /// `HUGEINT`, a signed 128-bit integer.
    Hugeint,
    /// `DECIMAL(precision, scale)`.
    Decimal {
        /// Digits in all.
        precision: u8,
        /// Digits after the point.
        scale: u8,
    },
    /// `DOUBLE`, an IEEE 754 double.
    Double,
    /// `VARCHAR`, UTF-8 text.
    Varchar,
    /// `BLOB`.
    Blob,
    /// `JSON`, text DuckDB has read as JSON, which BigQuery holds as a STRING.
    Json,
    /// `DATE`, a day of the proleptic Gregorian calendar.
    Date,
    /// `TIMESTAMP`, a date and time of day to the microsecond, without a zone.
    Timestamp,
    /// `TIMESTAMPTZ`, an instant to the microsecond.
    TimestampTz,
    /// `TIME`, a time of day to the microsecond.
    Time,
    /// `INTERVAL`: months, days and microseconds, each apart.
    Interval,
    /// A bare `NULL`, which takes the type its context gives it.
    Null,
}

impl DuckdbType {
    /// `INTEGER`, the type of an integer literal that fits 32 bits.
    pub const INTEGER: Self = Self::Signed { bits: 32 };
    /// `BIGINT`.
    pub const BIGINT: Self = Self::Signed { bits: 64 };

    /// The DuckDB name of the type, as a result's schema spells it.
    pub fn name(self) -> String {
        match self {
            Self::Boolean => "BOOLEAN".to_owned(),
            Self::Signed { bits: 8 } => "TINYINT".to_owned(),
            Self::Signed { bits: 16 } => "SMALLINT".to_owned(),
            Self::Signed { bits: 32 } => "INTEGER".to_owned(),
            Self::Signed { .. } => "BIGINT".to_owned(),
            Self::Unsigned { bits: 8 } => "UTINYINT".to_owned(),
            Self::Unsigned { bits: 16 } => "USMALLINT".to_owned(),
            Self::Unsigned { bits: 32 } => "UINTEGER".to_owned(),
            Self::Unsigned { .. } => "UBIGINT".to_owned(),
            Self::Hugeint => "HUGEINT".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision},{scale})"),
            Self::Double => "DOUBLE".to_owned(),
            Self::Varchar => "VARCHAR".to_owned(),
            Self::Blob => "BLOB".to_owned(),
            Self::Json => "JSON".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMP".to_owned(),
            Self::TimestampTz => "TIMESTAMPTZ".to_owned(),
            Self::Time => "TIME".to_owned(),
            Self::Interval => "INTERVAL".to_owned(),
            Self::Null => "NULL".to_owned(),
        }
    }

    /// The type as a recorded call names an argument's family: the name a column of the type adds as a cast key, `cast:<family>`, such as `INT` for INTEGER and `VARIANT` for JSON.
    pub fn family(self) -> String {
        match self {
            Self::Signed { bits: 32 } => "INT".to_owned(),
            Self::Decimal { .. } => "DECIMAL".to_owned(),
            Self::Json => "VARIANT".to_owned(),
            _ => self.name(),
        }
    }

    /// The BigQuery type holding the type's values; a bare NULL is INT64.
    pub fn bigquery_name(self) -> &'static str {
        match self {
            Self::Boolean => "BOOL",
            Self::Signed { .. } | Self::Unsigned { .. } | Self::Hugeint | Self::Null => "INT64",
            Self::Decimal { .. } => "NUMERIC",
            Self::Double => "FLOAT64",
            Self::Varchar | Self::Json => "STRING",
            Self::Blob => "BYTES",
            Self::Date => "DATE",
            Self::Timestamp => "DATETIME",
            Self::TimestampTz => "TIMESTAMP",
            Self::Time => "TIME",
            Self::Interval => "INTERVAL",
        }
    }

    /// The smallest and largest value of an integer type; `None` for every other type.
    pub fn integer_range(self) -> Option<(i128, i128)> {
        match self {
            Self::Signed { bits } => Some((-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)),
            Self::Unsigned { bits } => Some((0, (1i128 << bits) - 1)),
            Self::Hugeint => Some((i128::MIN, i128::MAX)),
            _ => None,
        }
    }

    /// The name DuckDB's overflow errors give an integer type, such as `INT32`.
    pub fn physical_name(self) -> String {
        match self {
            Self::Signed { bits } => format!("INT{bits}"),
            Self::Unsigned { bits } => format!("UINT{bits}"),
            Self::Hugeint => "INT128".to_owned(),
            other => other.name(),
        }
    }

    /// Whether the type is an integer.
    pub fn is_integer(self) -> bool {
        self.integer_range().is_some()
    }

    /// Whether the type is a date, a time, a timestamp or an interval.
    pub fn is_temporal(self) -> bool {
        matches!(
            self,
            Self::Date | Self::Timestamp | Self::TimestampTz | Self::Time | Self::Interval
        )
    }

    /// Whether the type is a number: an integer, a DECIMAL or a DOUBLE.
    pub fn is_numeric(self) -> bool {
        self.is_integer() || matches!(self, Self::Decimal { .. } | Self::Double)
    }

    /// The DECIMAL an integer type widens to in DECIMAL arithmetic: as many digits as its widest value.
    pub fn as_decimal(self) -> Option<(u8, u8)> {
        match self {
            Self::Decimal { precision, scale } => Some((precision, scale)),
            Self::Signed { bits: 8 } | Self::Unsigned { bits: 8 } => Some((3, 0)),
            Self::Signed { bits: 16 } | Self::Unsigned { bits: 16 } => Some((5, 0)),
            Self::Signed { bits: 32 } | Self::Unsigned { bits: 32 } => Some((10, 0)),
            Self::Signed { .. } => Some((19, 0)),
            Self::Unsigned { .. } => Some((20, 0)),
            Self::Hugeint => Some((38, 0)),
            _ => None,
        }
    }
}

/// What the caller lets a DuckDB conversion rely on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuckdbOptions {
    /// Write `lower` and `upper` as BigQuery's LOWER and UPPER with no guard, accepting BigQuery's case for the rare characters the engines map differently.
    pub case_mapping: bool,
    /// Read JSON numbers with the text they are stored as, where DuckDB re-prints them.
    pub json_number_text: bool,
}

/// BigQuery SQL for one DuckDB statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The BigQuery SQL.
    pub sql: String,
    /// Each result column's name and DuckDB type.
    pub columns: Vec<(String, DuckdbType)>,
    /// The rules applied.
    pub provenance: Provenance,
}

/// One converted expression: its BigQuery SQL, its DuckDB type and its value when conversion knows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emitted {
    /// The BigQuery SQL.
    pub(crate) sql: String,
    /// The DuckDB type.
    pub(crate) data_type: DuckdbType,
    /// The value, when the expression is a constant conversion computed.
    pub(crate) constant: Option<Constant>,
    /// Whether the SQL is one operand that needs no parentheses inside another expression.
    pub(crate) atomic: bool,
    /// Whether the value is an integer literal as written, which DuckDB fits to the other operand's integer type.
    pub(crate) integer_literal: bool,
    /// For a JSON value read, the SQL the read wrote and BigQuery's JSON text of the value, so a cast of the read itself reads a number without the text DuckDB prints.
    pub(crate) json_read: Option<(String, String)>,
}

impl Emitted {
    /// The SQL as an operand: parenthesised unless atomic.
    pub(crate) fn operand(&self) -> String {
        match self.atomic {
            true => self.sql.clone(),
            false => format!("({})", self.sql),
        }
    }
}

/// A value known when converting.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Constant {
    /// `NULL` of any type.
    Null,
    /// A BOOLEAN.
    Bool(bool),
    /// An integer.
    Int(i128),
    /// A DECIMAL, as its unscaled digits: the value times ten to its scale.
    Decimal(i128),
    /// A DOUBLE.
    Double(f64),
    /// A VARCHAR.
    Text(String),
    /// A BLOB.
    Bytes(Vec<u8>),
    /// A date, time or timestamp, as the BigQuery SQL that writes it: a literal, or the range guard's raise.
    Temporal(String),
    /// An interval within BigQuery's range.
    Interval(Span),
}

/// An interval's three parts, kept apart as DuckDB and BigQuery both keep them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    /// Months, years counting twelve.
    pub(crate) months: i64,
    /// Days.
    pub(crate) days: i64,
    /// Microseconds.
    pub(crate) micros: i64,
}
