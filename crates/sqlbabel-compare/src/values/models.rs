//! Canonical values and result sets.

use arrow::datatypes::SchemaRef;
use arrow::record_batch::RecordBatch;

/// One cell in a physical-type-independent form; equal values are structurally equal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanonicalValue {
    /// SQL NULL.
    Null,
    /// A boolean.
    Boolean(bool),
    /// An exact number with trailing zeros of the fraction removed.
    Number {
        /// The digits as an integer.
        unscaled: i128,
        /// Digits after the decimal point.
        scale: i8,
    },
    /// Exact integer digits outside the signed 128-bit range.
    WideInteger(String),
    /// A 32-bit float's bits; every NaN has one representation.
    Float32(u32),
    /// A 64-bit float's bits; every NaN has one representation.
    Float64(u64),
    /// Text.
    Text(String),
    /// Bytes.
    Binary(Vec<u8>),
    /// Days since 1970-01-01.
    Date(i64),
    /// Nanoseconds since midnight.
    Time(i64),
    /// Nanoseconds since 1970-01-01 00:00, and the zone label of zoned timestamps.
    Timestamp {
        /// Nanoseconds since the epoch, in UTC for zoned timestamps.
        nanos: i128,
        /// The Arrow zone label; absent for naive timestamps.
        zone: Option<String>,
    },
    /// An interval's three fields as held, compared field by field: one month is not 30 days, nor one day 24 hours.
    Interval {
        /// Whole months.
        months: i32,
        /// Whole days.
        days: i32,
        /// Microseconds.
        micros: i64,
    },
    /// A list's elements in order; a fixed-size array is a list too.
    List(Vec<CanonicalValue>),
    /// A struct's field values in field order; the column's type names the fields.
    Struct(Vec<CanonicalValue>),
}

/// A query result: its Arrow schema and batches.
#[derive(Clone, Debug)]
pub struct ResultSet {
    /// The schema, present even without rows.
    pub schema: SchemaRef,
    /// The rows.
    pub batches: Vec<RecordBatch>,
}
