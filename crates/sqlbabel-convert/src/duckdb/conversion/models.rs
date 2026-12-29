//! DuckDB conversion results and the types conversion tracks.

use crate::duckdb::conversion::constants::{NUMERIC_INTEGER_DIGITS, NUMERIC_SCALE};
use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

/// Statement-wide bindings and emitted names shared by declared query expressions.
#[derive(Debug)]
pub(crate) struct DeclaredProject<'a> {
    pub(crate) tables: &'a serde_json::Map<String, serde_json::Value>,
    pub(crate) target: sqlbabel_syntax::tokens::models::Dialect,
    pub(crate) log: &'a sqlbabel_diagnostics::provenance::models::ProvenanceLog,
    pub(crate) reserved: std::collections::BTreeSet<String>,
}

/// Names and types of a declared query, with rounding uses carried through direct projections.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeclaredOutput {
    pub(crate) columns: Vec<(String, DuckdbType)>,
    pub(crate) rounding: std::collections::BTreeMap<String, usize>,
}

/// A declared relation visible to expressions in the current SELECT.
#[derive(Debug)]
pub(crate) struct DeclaredInput {
    pub(crate) qualifier: String,
    pub(crate) path: Option<Vec<String>>,
    pub(crate) output: DeclaredOutput,
    pub(crate) unique_key: Option<Vec<String>>,
}

/// Typed rows available to a Databricks expression, identical across UNION ALL branches.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DatabricksInput {
    /// The inline relation's definition name and its visible qualifier.
    pub(crate) relation: Option<(String, String)>,
    /// A second binding of the same inline relation in a correlated predicate.
    pub(crate) outer: Option<String>,
    /// Columns before a filtered projection, for a second scan of its CTE.
    pub(crate) base_columns: Vec<(String, DuckdbType)>,
    /// Alias and sole column introduced by a lateral table function.
    pub(crate) generated: Option<(String, String)>,
    /// A standalone integer series with signed 32-bit endpoints.
    pub(crate) integer_series: bool,
    /// A named window local to this SELECT.
    pub(crate) window: Option<(String, serde_json::Value)>,
    /// The names and DuckDB types in projection order.
    pub(crate) columns: Vec<(String, DuckdbType)>,
    /// Only consumers with a known result for either sign may read these columns.
    pub(crate) infinite: Vec<String>,
    /// Integer or text keys whose literal values prove a total order across all rows.
    pub(crate) distinct: Vec<String>,
    /// Grouped decimal averages divide the scaled sum before rounding to DOUBLE.
    pub(crate) grouped: bool,
    /// Columns that a grouping set, cube or rollup can omit from a subtotal.
    pub(crate) subtotal_keys: Vec<String>,
    /// A predicate may remove the neighbours used for interpolation.
    pub(crate) filtered: bool,
    /// A unique grouping key makes even an unordered collection deterministic.
    pub(crate) singleton_groups: bool,
    /// Complete sets of non-null text literals for columns with no computed inputs.
    pub(crate) text_values: Vec<(String, Vec<String>)>,
    /// Binary literal columns decoded from checked hex text, as their uppercase hex.
    pub(crate) hex_values: Vec<(String, Vec<String>)>,
    /// Numeric literal columns in row order, including nulls so binary calls stay aligned.
    pub(crate) numeric_values: Vec<(String, Vec<Option<f64>>)>,
    /// Decimal inputs and lambda bindings for checked DOUBLE casts only.
    pub(crate) cast_values: Vec<(String, Vec<Option<f64>>)>,
    /// Wide decimal columns whose scaled values stay within the exact integer range of DOUBLE.
    pub(crate) small_decimals: Vec<String>,
    /// Whole decimal columns whose non-null values all fit a signed INT.
    pub(crate) int_decimals: Vec<String>,
    /// List columns small enough for stable grading across the entire input.
    pub(crate) stable_grades: Vec<String>,
    /// Ordered field names and types must agree across all branches, even for null records.
    pub(crate) records: Vec<(String, Vec<(String, DuckdbType)>)>,
}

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
    /// `UHUGEINT`, an unsigned 128-bit integer.
    Uhugeint,
    /// `BIT`, a string of bits, which the ClickHouse writer holds as text of `0` and `1`.
    Bit,
    /// `DECIMAL(precision, scale)`.
    Decimal {
        /// Digits in all.
        precision: u8,
        /// Digits after the point.
        scale: u8,
    },
    /// `FLOAT`, an IEEE 754 single.
    Float,
    /// `DOUBLE`, an IEEE 754 double.
    Double,
    /// `VARCHAR`, UTF-8 text.
    Varchar,
    /// `BLOB`.
    Blob,
    /// `JSON`, text DuckDB has read as JSON, which BigQuery holds as a STRING.
    Json,
    /// `UUID`, which BigQuery holds as a STRING of DuckDB's text: lowercase, hyphenated 8-4-4-4-12.
    Uuid,
    /// `DATE`, a day of the proleptic Gregorian calendar.
    Date,
    /// `TIMESTAMP`, a date and time of day to the microsecond, without a zone.
    Timestamp,
    /// `TIMESTAMPTZ`, an instant to the microsecond.
    TimestampTz,
    /// `TIME`, a time of day to the microsecond.
    Time,
    /// `TIMESTAMP_NS`, a date and time of day to the nanosecond, without a zone, from 1677 to 2262.
    TimestampNs,
    /// `TIME_NS`, a time of day to the nanosecond.
    TimeNs,
    /// `INTERVAL`: months, days and microseconds, each apart.
    Interval,
    /// A bare `NULL`, which takes the type its context gives it.
    Null,
    /// A list of one scalar element type, which BigQuery holds as an ARRAY; BigQuery holds no array of arrays.
    List(Element),
    /// A list of anonymous pairs. Neither field need have the other's type.
    Pairs(Element, Element),
    /// A STRUCT of scalar fields, whose names and types the value carries in `Emitted::fields`.
    Struct,
    /// A fixed-size array, such as `DOUBLE[3]`: every value holds `size` elements of one scalar type, which BigQuery holds as an ARRAY of that length.
    Array {
        /// Its elements' type.
        element: Element,
        /// How many elements every value holds.
        size: u32,
    },
}

/// A list's element type: a scalar DuckDB type, packed so that `DuckdbType` stays `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Element(u32);

impl Element {
    /// The element of a list of bare NULLs, `[]` or `[NULL]`.
    const NULL: Self = Self(u32::from_be_bytes([0, 14, 0, 0]));

    /// The element of a list of `data_type`; `None` for a list, which no list may hold here.
    pub fn of(data_type: DuckdbType) -> Option<Self> {
        let (tag, a, b) = match data_type {
            DuckdbType::Boolean => (0, 0, 0),
            DuckdbType::Signed { bits } => (1, bits, 0),
            DuckdbType::Unsigned { bits } => (2, bits, 0),
            DuckdbType::Hugeint => (3, 0, 0),
            DuckdbType::Decimal { precision, scale } => (4, precision, scale),
            DuckdbType::Double => (5, 0, 0),
            DuckdbType::Varchar => (6, 0, 0),
            DuckdbType::Blob => (7, 0, 0),
            DuckdbType::Json => (8, 0, 0),
            DuckdbType::Date => (9, 0, 0),
            DuckdbType::Timestamp => (10, 0, 0),
            DuckdbType::TimestampTz => (11, 0, 0),
            DuckdbType::Time => (12, 0, 0),
            DuckdbType::Interval => (13, 0, 0),
            DuckdbType::Null => (14, 0, 0),
            DuckdbType::Uuid => (15, 0, 0),
            DuckdbType::Float => (16, 0, 0),
            DuckdbType::TimestampNs => (17, 0, 0),
            DuckdbType::TimeNs => (18, 0, 0),
            DuckdbType::Uhugeint
            | DuckdbType::Bit
            | DuckdbType::List(_)
            | DuckdbType::Pairs(..)
            | DuckdbType::Array { .. }
            | DuckdbType::Struct => return None,
        };
        Some(Self(u32::from_be_bytes([0, tag, a, b])))
    }

    /// The element's type.
    pub fn get(self) -> DuckdbType {
        let [_, tag, a, b] = self.0.to_be_bytes();
        match tag {
            0 => DuckdbType::Boolean,
            1 => DuckdbType::Signed { bits: a },
            2 => DuckdbType::Unsigned { bits: a },
            3 => DuckdbType::Hugeint,
            4 => DuckdbType::Decimal {
                precision: a,
                scale: b,
            },
            5 => DuckdbType::Double,
            6 => DuckdbType::Varchar,
            7 => DuckdbType::Blob,
            8 => DuckdbType::Json,
            9 => DuckdbType::Date,
            10 => DuckdbType::Timestamp,
            11 => DuckdbType::TimestampTz,
            12 => DuckdbType::Time,
            13 => DuckdbType::Interval,
            15 => DuckdbType::Uuid,
            16 => DuckdbType::Float,
            17 => DuckdbType::TimestampNs,
            18 => DuckdbType::TimeNs,
            _ => DuckdbType::Null,
        }
    }
}

impl Serialize for Element {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.get().serialize(serializer)
    }
}

impl DuckdbType {
    /// `INTEGER`, the type of an integer literal that fits 32 bits.
    pub const INTEGER: Self = Self::Signed { bits: 32 };
    /// `BIGINT`.
    pub const BIGINT: Self = Self::Signed { bits: 64 };

    /// A list of `element`, which must not be a list.
    pub fn list_of(element: Self) -> Self {
        Self::List(Element::of(element).unwrap_or(Element::NULL))
    }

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
            Self::Uhugeint => "UHUGEINT".to_owned(),
            Self::Bit => "BIT".to_owned(),
            Self::Decimal { precision, scale } => format!("DECIMAL({precision},{scale})"),
            Self::Float => "FLOAT".to_owned(),
            Self::Double => "DOUBLE".to_owned(),
            Self::Varchar => "VARCHAR".to_owned(),
            Self::Blob => "BLOB".to_owned(),
            Self::Json => "JSON".to_owned(),
            Self::Uuid => "UUID".to_owned(),
            Self::Date => "DATE".to_owned(),
            Self::Timestamp => "TIMESTAMP".to_owned(),
            Self::TimestampTz => "TIMESTAMPTZ".to_owned(),
            Self::Time => "TIME".to_owned(),
            Self::TimestampNs => "TIMESTAMP_NS".to_owned(),
            Self::TimeNs => "TIME_NS".to_owned(),
            Self::Interval => "INTERVAL".to_owned(),
            Self::Null => "NULL".to_owned(),
            Self::List(element) => format!("{}[]", element.get().name()),
            Self::Pairs(a, b) => format!("STRUCT({}, {})[]", a.get().name(), b.get().name()),
            Self::Array { element, size } => format!("{}[{size}]", element.get().name()),
            Self::Struct => "STRUCT".to_owned(),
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

    /// Whether the declared decimal needs more whole or fractional digits than NUMERIC.
    pub(crate) fn needs_bignumeric(self) -> bool {
        matches!(self, Self::Decimal {precision, scale} if scale > NUMERIC_SCALE || precision - scale > NUMERIC_INTEGER_DIGITS)
    }

    /// The BigQuery type holding the type's values; a bare NULL is INT64.
    pub fn bigquery_name(self) -> &'static str {
        match self {
            Self::Boolean => "BOOL",
            Self::Signed { .. }
            | Self::Unsigned { .. }
            | Self::Hugeint
            | Self::Uhugeint
            | Self::Null => "INT64",
            ty if ty.needs_bignumeric() => "BIGNUMERIC",
            Self::Decimal { .. } => "NUMERIC",
            Self::Float | Self::Double => "FLOAT64",
            Self::Varchar | Self::Json | Self::Uuid | Self::Bit => "STRING",
            Self::Blob => "BYTES",
            Self::Date => "DATE",
            Self::Timestamp | Self::TimestampNs => "DATETIME",
            Self::TimestampTz => "TIMESTAMP",
            Self::Time | Self::TimeNs => "TIME",
            Self::Interval => "INTERVAL",
            Self::List(element) | Self::Array { element, .. } => match element.get() {
                Self::Boolean => "ARRAY<BOOL>",
                ty if ty.needs_bignumeric() => "ARRAY<BIGNUMERIC>",
                Self::Decimal { .. } => "ARRAY<NUMERIC>",
                Self::Float | Self::Double => "ARRAY<FLOAT64>",
                Self::Varchar | Self::Json | Self::Uuid => "ARRAY<STRING>",
                Self::Blob => "ARRAY<BYTES>",
                Self::Date => "ARRAY<DATE>",
                Self::Timestamp => "ARRAY<DATETIME>",
                Self::TimestampTz => "ARRAY<TIMESTAMP>",
                Self::Time => "ARRAY<TIME>",
                Self::Interval => "ARRAY<INTERVAL>",
                _ => "ARRAY<INT64>",
            },
            Self::Struct => "STRUCT",
            Self::Pairs(..) => "ARRAY<STRUCT>",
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

    /// Whether the type is an integer, decimal or floating-point number.
    pub fn is_numeric(self) -> bool {
        self.is_integer() || matches!(self, Self::Decimal { .. } | Self::Float | Self::Double)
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
    /// Accept any order for list aggregates without ORDER BY.
    pub array_agg_any_order: bool,
    /// Accept any order for string aggregates without ORDER BY.
    pub listagg_any_order: bool,
    /// Use ordinary sums and averages in place of compensated ones.
    pub uncompensated_sum: bool,
    /// Accept the target's order of floating accumulation.
    pub float_sum_any_order: bool,
    /// Accept any order for list set operations.
    pub list_any_order: bool,
    /// Accept BigQuery's floating-point accumulation for statistical aggregates.
    pub statistic_rounding: bool,
    /// Return direct BIT literals as text.
    pub bit_as_text: bool,
    /// Accept a fresh random sample drawn by BigQuery.
    pub sample_different_rows: bool,
    /// Accept NUMERIC result columns in place of a different decimal precision or scale.
    pub numeric_result_precision: bool,
    /// Accept microsecond result columns in place of finer time precision.
    pub microsecond_result: bool,
    /// Return oversized direct BIGNUM literals as decimal text.
    pub wide_integer_as_text: bool,
    /// Return direct TIMETZ results as text.
    pub time_with_offset_as_text: bool,
    /// Write `lower` and `upper` as BigQuery's LOWER and UPPER with no guard, accepting BigQuery's case for the rare characters the engines map differently.
    pub case_mapping: bool,
    /// Read JSON numbers with the text they are stored as, where DuckDB re-prints them.
    pub json_number_text: bool,
    /// The SQL defines a view, which cannot call the temporary functions some conversions define: refuse those.
    pub view: bool,
    /// The SQL is a reader's output with each site the writer lowers replaced by a step call: lower those calls.
    pub steps: bool,
}

/// Project declarations and optional exact-case mappings of dotted BigQuery result labels.
#[derive(Debug)]
pub struct ProjectBindings<'a> {
    /// Physical relations with ordered source columns.
    pub tables: &'a serde_json::Map<String, serde_json::Value>,
    /// Logical label to physical name, in the returned schema only.
    pub outputs: Option<&'a std::collections::BTreeMap<String, String>>,
}

impl<'a> From<&'a serde_json::Map<String, serde_json::Value>> for ProjectBindings<'a> {
    fn from(tables: &'a serde_json::Map<String, serde_json::Value>) -> Self {
        Self {
            tables,
            outputs: None,
        }
    }
}

/// BigQuery SQL for one DuckDB statement, and what the conversion relied on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// The BigQuery SQL.
    pub sql: String,
    /// The statements to run first: each temporary JavaScript function the SQL calls, defined once.
    pub setup: Vec<String>,
    /// Each result column's name and DuckDB type.
    pub columns: Vec<(String, DuckdbType)>,
    /// A result label that cannot be represented on the target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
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
    /// For a list, when it is NULL, so that a result column can raise in place of the NULL.
    pub(crate) list_null: ListNull,
    /// For a STRUCT, its fields in order; empty for every other type.
    pub(crate) fields: Vec<Field>,
}

/// A field of a STRUCT value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    /// Its name; empty in an unnamed struct, a TUPLE.
    pub(crate) name: String,
    /// Its type, a scalar.
    pub(crate) data_type: DuckdbType,
    /// The BigQuery SQL that reads it, empty where none can, as for an unnamed struct's column.
    pub(crate) sql: String,
}

/// When a list is NULL, as far as conversion knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ListNull {
    /// Any value may be NULL.
    #[default]
    Unknown,
    /// Never: an array literal, or BigQuery's ARRAY of a subquery.
    Never,
    /// Exactly when the condition holds, the SQL being `IF(condition, NULL, otherwise)`: the condition and the SQL otherwise.
    When(String, String),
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
    /// A list of known elements.
    List(Vec<Constant>),
    /// A STRUCT of known fields, in order: each one's name, empty in a TUPLE, its type and its value.
    Struct(Vec<(String, DuckdbType, Constant)>),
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

/// An effect case converted: its setup, its statements and its probes as BigQuery SQL over the scratch datasets, and the rules used.
#[derive(Clone, Debug)]
pub struct ConvertedEffect {
    /// The setup, one statement per source statement.
    pub setup: Vec<String>,
    /// The statements under test, one per source statement.
    pub statements: Vec<String>,
    /// The probes, each reading one table's rows.
    pub probes: Vec<String>,
    /// The rules used.
    pub provenance: Provenance,
}

/// A step proof's inputs as a writer's runner takes them.
#[derive(Clone, Copy, Debug)]
pub struct StepInputs<'a> {
    /// Each operand's name and family, in the step's order.
    pub operands: &'a [(&'a str, &'a str)],
    /// Each input row: one value's text per operand, or `None` for NULL.
    pub rows: &'a [Vec<Option<String>>],
    /// The message each of the step's guards raises, in the step's order; `{guard.<k>}` in a lowering stands for guard `k`'s.
    pub guards: &'a [&'a str],
    /// A NUMBER step's result scale, which the text of each result shows in full; `None` for a step of fixed types.
    pub scale: Option<u8>,
    /// Whether the step's result is a FLOAT, whose text each engine writes as its exact binary value.
    pub float: bool,
    /// Compare naive timestamps as exact signed microseconds from the epoch.
    pub timestamp: bool,
    /// Compare clock readings as exact nanoseconds since midnight.
    pub clock: bool,
}
