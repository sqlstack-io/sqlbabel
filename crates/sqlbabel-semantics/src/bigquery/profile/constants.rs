//! The values BigQuery's profile and lineage rules read.

/// The arguments of `DATE(year, month, day)`.
pub(crate) const DATE_FROM_PARTS_ARGUMENTS: usize = 3;
/// BigQuery's functions that take a date part, with the part's argument position.
pub(crate) const BIGQUERY_DATE_PART_FUNCTIONS: [(&str, usize); 9] = [
    ("DATE_TRUNC", 1),
    ("DATETIME_TRUNC", 1),
    ("TIMESTAMP_TRUNC", 1),
    ("TIME_TRUNC", 1),
    ("LAST_DAY", 1),
    ("DATE_DIFF", 2),
    ("DATETIME_DIFF", 2),
    ("TIMESTAMP_DIFF", 2),
    ("TIME_DIFF", 2),
];
/// The date parts BigQuery writes with a weekday argument, as `WEEK(MONDAY)`.
pub(crate) const BIGQUERY_WEEKDAY_PARTS: [&str; 1] = ["WEEK"];
/// The keyword tag the BigQuery parser gives a statement that starts with a pipe operator.
pub(crate) const SUBPIPELINE_TAG: &str = "SUBPIPELINE";
/// The rule BigQuery refuses such a statement under.
pub(crate) const SUBPIPELINE_RULE: &str = "E289";
/// BigQuery's message for it.
pub(crate) const SUBPIPELINE_REFUSAL: &str = "Statement not supported: SubpipelineStatement";
/// Additional GoogleSQL aggregates, including the namespace of sketch functions.
pub(crate) const BIGQUERY_AGGREGATES: &[&str] = &[
    "APPROX_QUANTILES",
    "APPROX_TOP_COUNT",
    "APPROX_TOP_SUM",
    "ARRAY_CONCAT_AGG",
    "COUNTIF",
    "HLL_COUNT.INIT",
    "HLL_COUNT.MERGE",
    "HLL_COUNT.MERGE_PARTIAL",
    "JSON_ARRAY_AGG",
    "JSON_OBJECT_AGG",
    "KLL_QUANTILES.INIT_INT64",
    "KLL_QUANTILES.MERGE_INT64",
    "LOGICAL_AND",
    "LOGICAL_OR",
    "ST_CENTROID_AGG",
    "ST_EXTENT",
    "ST_UNION_AGG",
];
