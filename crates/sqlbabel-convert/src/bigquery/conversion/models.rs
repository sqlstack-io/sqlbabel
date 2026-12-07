//! BigQuery conversion results and the types conversion tracks.

use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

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
}

impl BigqueryType {
    /// The DuckDB type holding the same values.
    pub fn duckdb_name(self) -> &'static str {
        match self {
            Self::Bool => "BOOLEAN",
            Self::Int64 | Self::Null => "BIGINT",
            Self::Float64 => "DOUBLE",
            Self::Numeric => "DECIMAL(38, 9)",
            Self::String => "VARCHAR",
            Self::Bytes => "BLOB",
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
}
