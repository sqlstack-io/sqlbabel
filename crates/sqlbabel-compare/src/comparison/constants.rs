//! Snowflake types the comparison treats specially.

pub(crate) const SPATIAL_INTEGER_TYPE: &str = "NUMBER(0,0)";
pub(crate) const VECTOR_TYPE: &str = "VECTOR";
/// Replay tags DuckDB's signed 128-bit integers, which share an Arrow layout with decimals.
pub const DUCKDB_LOGICAL_TYPE: &str = "sqlbabel.duckdb.logical_type";
/// DuckDB's signed 128-bit logical type.
pub const HUGEINT: &str = "HUGEINT";
pub(crate) const INT128: &str = "INT128";
/// Snowflake types returned as JSON text, compared without whitespace outside strings.
pub const SEMI_STRUCTURED_TYPES: &[&str] = &["VARIANT", "OBJECT", "ARRAY"];

/// How a recorded array type starts, as BigQuery writes it: `ARRAY<element>`.
pub const ARRAY_START: &str = "ARRAY<";
/// How a recorded struct type starts, as BigQuery writes it: `STRUCT<name type, ...>`.
pub const STRUCT_START: &str = "STRUCT<";
/// How BigQuery names an unnamed struct's fields, `_field_1` on.
pub const UNNAMED_RECORDED_FIELD: &str = "_field_";
/// How DuckDB names an unnamed struct's fields in Arrow, `element1` on.
pub const UNNAMED_DUCKDB_FIELD: &str = "element";
