//! The values Databricks SQL's profile and lineage rules read.

/// Databricks' fixed-point type, whose precision and scale default when omitted.
pub(crate) const DATABRICKS_DECIMAL: &str = "DECIMAL";
/// The precision and scale of a Databricks DECIMAL declared without them.
pub(crate) const DATABRICKS_DEFAULT_DECIMAL: (u32, u32) = (10, 0);
/// The arguments of a two-argument function.
pub(crate) const TWO_ARGUMENTS: usize = 2;
/// Databricks' name for the n-th column of a VALUES list, numbered from 1.
pub(crate) const DATABRICKS_VALUES_COLUMN: &str = "col";
/// Additional plain calls that aggregate rows in Databricks SQL.
pub(crate) const DATABRICKS_AGGREGATES: &[&str] = &[
    "ANY",
    "BITMAP_CONSTRUCT_AGG",
    "BITMAP_OR_AGG",
    "COLLECT_LIST",
    "COLLECT_SET",
    "COUNT_MIN_SKETCH",
    "EVERY",
    "FIRST",
    "FIRST_VALUE",
    "HISTOGRAM_NUMERIC",
    "HLL_SKETCH_AGG",
    "HLL_UNION_AGG",
    "LAST",
    "LAST_VALUE",
    "MEAN",
    "PERCENTILE",
    "PERCENTILE_APPROX",
    "SCHEMA_OF_JSON_AGG",
    "SKEWNESS",
    "SOME",
    "STD",
    "TRY_AVG",
    "TRY_SUM",
];
