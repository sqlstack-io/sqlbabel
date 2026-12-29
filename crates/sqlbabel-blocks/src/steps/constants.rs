//! How converted SQL marks the steps it computes until the markers are stripped.

use crate::steps::_helpers::catalogue::temporal;
use crate::steps::models::FloatSpelling;
use crate::times::models::TimeFormat;

/// The variadic constructor with ClickHouse element promotion.
pub const CLICKHOUSE_ARRAY_ID: &str = "clickhouse.array";
/// The positional constructor that retains each field type.
pub const CLICKHOUSE_TUPLE_ID: &str = "clickhouse.tuple";
/// The ordered map constructor with distinct keys.
pub const CLICKHOUSE_MAP_ID: &str = "clickhouse.map";
/// Date arithmetic on a wrapping unsigned day count.
pub const SHIFT_DAYS_ID: &str = "clickhouse.shift_days";
/// UTC DateTime arithmetic on a wrapping unsigned second count.
pub const SHIFT_SECONDS_ID: &str = "clickhouse.shift_seconds";
/// Preserve each element of an integer array.
pub const ARRAY_IDENTITY_ID: &str = "clickhouse.array_identity";
/// Add one captured integer to each element.
pub const ARRAY_ADD_ID: &str = "clickhouse.array_add";
/// Multiply each element by one captured integer.
pub const ARRAY_MULTIPLY_ID: &str = "clickhouse.array_multiply";
/// A whole-group integer order statistic at exactly one half.
pub const EXACT_MEDIAN_ID: &str = "clickhouse.exact_median";
/// A one-dimensional integer list projection.
pub const ARRAY_PROJECT_ID: &str = "clickhouse.array_project";
/// An unsigned bitmap expression observed through a terminal consumer.
pub const BITMAP_RESULT_ID: &str = "clickhouse.bitmap_result";
/// Each zero-argument array has a fixed element type and a complete proof ID.
pub const EMPTY_ARRAYS: &[(&str, &str, &str)] = &[
    ("UInt8", "UTINYINT", "clickhouse.empty_array_uint8"),
    ("UInt16", "USMALLINT", "clickhouse.empty_array_uint16"),
    ("UInt32", "UINTEGER", "clickhouse.empty_array_uint32"),
    ("UInt64", "UBIGINT", "clickhouse.empty_array_uint64"),
    ("Int8", "TINYINT", "clickhouse.empty_array_int8"),
    ("Int16", "SMALLINT", "clickhouse.empty_array_int16"),
    ("Int32", "INTEGER", "clickhouse.empty_array_int32"),
    ("Int64", "BIGINT", "clickhouse.empty_array_int64"),
    ("Float32", "FLOAT", "clickhouse.empty_array_float32"),
    ("Float64", "DOUBLE", "clickhouse.empty_array_float64"),
    ("String", "VARCHAR", "clickhouse.empty_array_string"),
    ("Date", "DATE", "clickhouse.empty_array_date"),
    ("DateTime", "TIMESTAMP", "clickhouse.empty_array_datetime"),
];
/// Integer reductions over all input rows.
pub const INTEGER_AGGREGATE_ID: &str = "clickhouse.integer_aggregate";
/// Pointwise operations on positional integer fields.
pub const TUPLE_OPERATION_ID: &str = "clickhouse.tuple_operation";
/// Two-coordinate array metrics and positional tuple normalization.
pub const VECTOR_METRIC_ID: &str = "clickhouse.vector_metric";
/// Real-valued functions of integer inputs converted to double precision.
pub const INTEGER_MATH_ID: &str = "clickhouse.integer_math";
/// Half-rank interpolation where the source difference does not overflow.
pub const INTERPOLATED_MEDIAN_ID: &str = "clickhouse.interpolated_median";
/// The largest complete sample held by ClickHouse's default quantile reservoir.
pub const RESERVOIR_CAPACITY: usize = 8192;
/// Number of observations in the exact inline timing histogram.
pub const TIMING_CAPACITY: usize = 31;
/// UInt32 keys are stored directly until this many distinct values have been inserted.
pub const HLL_SMALL_CAPACITY: usize = 16;
/// At accuracy 100, every GK merge delta stays zero and all TDigest centroids stay separate.
pub const EXACT_RANK_CAPACITY: usize = 49;
/// Whole-group byte reductions with separate weight, determinator and ordering domains.
pub const WEIGHTED_REDUCTION_ID: &str = "clickhouse.weighted_reduction";
/// Whole-group statistics with exact integer accumulation.
pub const INTEGER_MOMENTS_ID: &str = "clickhouse.integer_moments";
/// Bounded conversions to Int128 and UInt128.
pub const WIDE_INTEGER_CAST_ID: &str = "clickhouse.wide_integer_cast";
/// Type-dependent constants and overflow checks on physical inputs.
pub const TYPE_PROPERTY_ID: &str = "clickhouse.type_property";
/// Clamp integer inputs to a nonempty list of finite boundaries.
pub const ROUND_DOWN_ID: &str = "clickhouse.round_down";
/// Ordered UTF-8 fields with an operation-specific delimiter policy.
pub const TEXT_SPLIT_ID: &str = "clickhouse.text_split";
/// Normalize a bounded UTF-8 column in one of the four Unicode forms.
pub const NORMALIZE_TEXT_ID: &str = "clickhouse.normalize_text";
/// HTTP components with unambiguous authorities and query parameters.
pub const URL_COMPONENT_ID: &str = "clickhouse.url_component";
/// Inspect one statically typed value freshly cast to Dynamic.
pub const DYNAMIC_VALUE_ID: &str = "clickhouse.dynamic_value";
/// Preserve exact integer spellings and case-sensitive key order.
pub const JSON_FIELDS_ID: &str = "clickhouse.json_fields";
/// Fixed literal fields with exact arity and NULL propagation.
pub const TEXT_FORMAT_ID: &str = "clickhouse.text_format";
/// Literal patterns with case-sensitive substring semantics.
pub const TEXT_MATCH_ID: &str = "clickhouse.text_match";
/// Byte similarity with an unambiguous ordered match for each window.
pub const TEXT_SIMILARITY_ID: &str = "clickhouse.text_similarity";
/// Bound each formatted value to one MiB before emitting concatenation.
pub(crate) const FORMAT_BYTE_LIMIT: usize = 1 << 20;
/// Maximum DNS presentation length without the trailing root dot.
pub(crate) const DNS_NAME_BYTES: usize = 253;
/// Maximum size of one DNS label.
pub(crate) const DNS_LABEL_BYTES: usize = 63;
/// Splits at exactly one byte, even in multibyte input.
pub(crate) const SPLIT_BY_CHAR: &str = "splitByChar";
/// Returns the reversed fields joined with the original separator.
pub(crate) const REVERSE_BY_SEPARATOR: &str = "reverseBySeparator";
/// Steps whose sites carry every operand's concrete type in order.
pub const TYPED_IDS: &[&str] = &[
    TEXT_MATCH_ID,
    TEXT_SIMILARITY_ID,
    JSON_FIELDS_ID,
    TEXT_FORMAT_ID,
    DYNAMIC_VALUE_ID,
    URL_COMPONENT_ID,
    NORMALIZE_TEXT_ID,
    TEXT_SPLIT_ID,
    ROUND_DOWN_ID,
    TYPE_PROPERTY_ID,
    WEIGHTED_REDUCTION_ID,
    WIDE_INTEGER_CAST_ID,
    INTEGER_MOMENTS_ID,
    INTERPOLATED_MEDIAN_ID,
    INTEGER_MATH_ID,
    VECTOR_METRIC_ID,
    TUPLE_OPERATION_ID,
    INTEGER_AGGREGATE_ID,
    ARRAY_PROJECT_ID,
    BITMAP_RESULT_ID,
    EXACT_MEDIAN_ID,
    CLICKHOUSE_ARRAY_ID,
    CLICKHOUSE_TUPLE_ID,
    CLICKHOUSE_MAP_ID,
    SHIFT_DAYS_ID,
    SHIFT_SECONDS_ID,
    ARRAY_IDENTITY_ID,
    ARRAY_ADD_ID,
    ARRAY_MULTIPLY_ID,
];
/// Registered local catalogue programs, named by the setup each consumes.
pub const CATALOGUE_TABLE: &str = crate::steps::_helpers::catalogue::closed::TABLE.id;
/// Local database setup.
pub const CATALOGUE_DATABASE: &str = crate::steps::_helpers::catalogue::closed::DATABASE.id;
/// Local function setup.
pub const CATALOGUE_MACRO: &str = crate::steps::_helpers::catalogue::closed::MACRO.id;
/// Local sequence setup.
pub const CATALOGUE_SEQUENCE: &str = crate::steps::_helpers::catalogue::closed::SEQUENCE.id;
/// Local stage setup.
pub const CATALOGUE_STAGE: &str = crate::steps::_helpers::catalogue::closed::STAGE.id;
/// Local type setup.
pub const CATALOGUE_TYPE: &str = crate::steps::_helpers::catalogue::closed::TYPE.id;
/// Local variable setup.
pub const CATALOGUE_VARIABLE: &str = crate::steps::_helpers::catalogue::closed::VARIABLE.id;

/// How a tuple holds a FLOAT result, which has no precision or scale.
pub(crate) const FLOAT_RESULT: (u8, u8) = (0, 0);
/// Strict AUTO date parsing.
pub const AUTO_DATE_ID: &str = crate::steps::_helpers::catalogue::auto_dates::AUTO_DATE.id;
/// Nullable AUTO date parsing.
pub const TRY_AUTO_DATE_ID: &str = crate::steps::_helpers::catalogue::auto_dates::TRY_AUTO_DATE.id;
/// The aggregate step summing FLOAT values.
pub const FLOAT_SUM_ID: &str = crate::steps::_helpers::catalogue::moments::FLOAT_SUM.id;

/// What opens a step marker; a private-use character no converted SQL holds once markers are stripped.
pub const MARKER_OPEN: char = '\u{E000}';
/// The hex digits of the nonce every step marker carries after its opening delimiter.
pub const NONCE_DIGITS: usize = 16;
/// What closes a step marker.
pub const MARKER_CLOSE: char = '\u{E001}';
/// The tag of a marker opening a site's lowering, followed by the site's index.
pub const SITE_TAG: char = 's';
/// The tag of a marker opening one of a site's operands, followed by the site's index, a dot and the operand's position.
pub const OPERAND_TAG: char = 'o';
/// What precedes the tag of a closing marker.
pub const CLOSING: char = '/';
/// The writers that lower steps, each with its own proofs under `steps/<writer>/` in the evidence.
pub const STEP_WRITERS: &[&str] = &["bigquery", "clickhouse", DATABRICKS_WRITER];
/// The name Databricks's step proofs and storage widths go by.
pub const DATABRICKS_WRITER: &str = "databricks";
/// The type classes of each typed step with a recorded proof, by writer, step id and proof directory; a writer marks a site of any other class unverified, and `step-proofs` checks the list against the pinned evidence.
pub const PROVEN_CLASSES: &[(&str, &str, &str)] = &[
    ("bigquery", "snowflake.add", "540212d5219a9250"),
    ("bigquery", "snowflake.divide", "053786986f752c61"),
    ("bigquery", "snowflake.divide", "19d9fce37648ba11"),
    ("bigquery", "snowflake.divide", "2ad15c4d7d2c64fa"),
    ("bigquery", "snowflake.divide", "5d375881b9195912"),
    ("bigquery", "snowflake.divide", "a414c94f20aea9d5"),
    ("bigquery", "snowflake.divide", "d5a4c49192f9ccc3"),
    ("bigquery", "snowflake.divide", "ed6853ad0d405a08"),
    ("bigquery", "snowflake.divide", "f7be94fea2e97db9"),
    ("bigquery", "snowflake.multiply", "40c954a4aa99c3ed"),
    ("bigquery", "snowflake.number_to_float", "64deda95fe81a964"),
    ("bigquery", "snowflake.subtract", "ed902b066840231f"),
    ("clickhouse", "snowflake.add", "334c7b79c134b40c"),
    ("clickhouse", "snowflake.divide", "45529ca54b6b4130"),
    ("clickhouse", "snowflake.divide", "4d9d692041fa2d8c"),
    ("clickhouse", "snowflake.divide", "53824737547b8e0a"),
    ("clickhouse", "snowflake.divide", "6e7b6ebf6e24b399"),
    ("clickhouse", "snowflake.divide", "88157e5848f7f33c"),
    ("clickhouse", "snowflake.divide", "89fa171cde18e87a"),
    ("clickhouse", "snowflake.divide", "b09fbcd3dc0007a8"),
    ("clickhouse", "snowflake.multiply", "c586ba9b9ba0462e"),
    (
        "clickhouse",
        "snowflake.number_to_float",
        "5bfc1272d3ee4c50",
    ),
    ("clickhouse", "snowflake.subtract", "939384e37b2e97ae"),
    (DATABRICKS_WRITER, "snowflake.add", "9d97178b0d6d25d4"),
    (DATABRICKS_WRITER, "snowflake.divide", "0bc251b6370b8ed1"),
    (DATABRICKS_WRITER, "snowflake.divide", "1bacd648423c83e1"),
    (DATABRICKS_WRITER, "snowflake.divide", "7fa7976cc208c3b8"),
    (DATABRICKS_WRITER, "snowflake.divide", "a05f863e63cd9849"),
    (DATABRICKS_WRITER, "snowflake.divide", "c6041e8af5cf93ec"),
    (DATABRICKS_WRITER, "snowflake.divide", "d5b7d96090d27872"),
    (DATABRICKS_WRITER, "snowflake.divide", "da000c10453d4332"),
    (DATABRICKS_WRITER, "snowflake.divide", "f28b07751773f0d7"),
    (DATABRICKS_WRITER, "snowflake.multiply", "4a7ea788b1f2b694"),
    (
        DATABRICKS_WRITER,
        "snowflake.number_to_float",
        "5e785b01d6b3c92d",
    ),
    (DATABRICKS_WRITER, "snowflake.subtract", "a8293ec4fbfc5c9c"),
];
/// The function a writer's input calls in place of a site it lowers: the step id as a string, then the operands in the step's order.
pub const STEP_CALL: &str = "sqlbabel_step";
/// Where each writer, with DuckDB, changes how it stores a NUMBER: DuckDB at 4, 9, 18 and 38 digits (16 to 128 bits), Databricks past 18 (a long to a big decimal), ClickHouse at 9, 18 and 38 (Decimal32 to Decimal256) and BigQuery past 29 digits or scale 9 (NUMERIC to BIGNUMERIC).
pub const STEP_WIDTHS: &[(&str, crate::steps::models::WidthThresholds)] = &[
    (
        "bigquery",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 29, 38],
            scale: &[9],
        },
    ),
    (
        "clickhouse",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 38],
            scale: &[],
        },
    ),
    (
        "databricks",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 38],
            scale: &[],
        },
    ),
];
/// The most digits a NUMBER holds.
pub const NUMBER_DIGITS: u8 = 38;
/// Integer casts indexed by the number of digits minus one.
pub const INTEGER_CASTS: &[&str] = &[
    crate::steps::_helpers::catalogue::numbers::ONE_DIGIT.id,
    crate::steps::_helpers::catalogue::numbers::TWO_DIGITS.id,
];
/// How many hex digits of a type class key's SHA-256 name the class's proof directory.
pub const CLASS_DIR_DIGITS: usize = 16;

/// The family of an aggregate step's window operand, the ` OVER (...)` text after each of its aggregates.
pub const WINDOW_FAMILY: &str = "window";
/// One fixed DECIMAL(38,0), distinct from a polymorphic NUMBER site.
pub const DECIMAL38_FAMILY: &str = "decimal38";

/// How DuckDB spells a step proof's exact FLOAT text.
pub const DUCKDB_FLOAT: FloatSpelling = FloatSpelling {
    nan: "isnan",
    log2: "log2({a})",
    integer: "BIGINT",
    text: "VARCHAR",
};
/// Day and ISO parts use the same integer extraction for dates and local timestamps, then a typed cast.
pub const SPLIT_CALENDAR_PARTS: &[(&str, (&str, &str, &str), &str)] = &[
    (
        "day",
        (
            temporal::DATE_DAY.id,
            temporal::TIMESTAMP_DAY.id,
            temporal::NANOS_DAY.id,
        ),
        temporal::DAY_NUMBER.id,
    ),
    (
        "dow",
        (
            temporal::DATE_DAYOFWEEK.id,
            temporal::TIMESTAMP_DAYOFWEEK.id,
            temporal::NANOS_DAYOFWEEK.id,
        ),
        temporal::DAY_NUMBER.id,
    ),
    (
        "doy",
        (
            temporal::DATE_DAYOFYEAR.id,
            temporal::TIMESTAMP_DAYOFYEAR.id,
            temporal::NANOS_DAYOFYEAR.id,
        ),
        temporal::YEAR_DAY_NUMBER.id,
    ),
    ISO_PARTS[0],
    ISO_PARTS[1],
];
/// ISO parts use the same integer extraction for dates and local timestamps, then a typed cast.
pub const ISO_PARTS: &[(&str, (&str, &str, &str), &str)] = &[
    (
        "week",
        (
            temporal::DATE_WEEK.id,
            temporal::TIMESTAMP_WEEK.id,
            temporal::NANOS_WEEK.id,
        ),
        temporal::WEEK_NUMBER.id,
    ),
    (
        "isoyear",
        (
            temporal::DATE_YEAROFWEEK.id,
            temporal::TIMESTAMP_YEAROFWEEK.id,
            temporal::NANOS_YEAROFWEEK.id,
        ),
        temporal::WEEK_YEAR_NUMBER.id,
    ),
];
/// Calendar parts of a DATE, including the aliases that share an ISO calculation.
pub const CALENDAR_STEPS: &[(&str, &str)] = &[
    ("YEAR", temporal::DATE_YEAR.id),
    ("QUARTER", temporal::DATE_QUARTER.id),
    ("MONTH", temporal::DATE_MONTH.id),
    ("DAY", temporal::DATE_DAY.id),
    ("WEEK", temporal::DATE_WEEK.id),
    ("WEEKISO", temporal::DATE_WEEK.id),
    ("YEAROFWEEK", temporal::DATE_YEAROFWEEK.id),
    ("YEAROFWEEKISO", temporal::DATE_YEAROFWEEK.id),
    ("DAYOFWEEK", temporal::DATE_DAYOFWEEK.id),
    ("DAYOFWEEKISO", temporal::DATE_DAYOFWEEKISO.id),
    ("DAYOFYEAR", temporal::DATE_DAYOFYEAR.id),
];

/// Calendar units with their DATE truncation and difference steps.
pub const DATE_BOUNDARIES: &[(&str, &str, &str)] = &[
    ("YEAR", temporal::TRUNC_YEAR.id, temporal::DIFF_YEAR.id),
    (
        "QUARTER",
        temporal::TRUNC_QUARTER.id,
        temporal::DIFF_QUARTER.id,
    ),
    ("MONTH", temporal::TRUNC_MONTH.id, temporal::DIFF_MONTH.id),
    ("WEEK", temporal::TRUNC_WEEK.id, temporal::DIFF_WEEK.id),
    ("DAY", temporal::TRUNC_DAY.id, temporal::DIFF_DAY.id),
];

/// Registered weekday shifts and their arithmetic directions.
pub(crate) const WEEKDAY_SHIFTS: [(&str, &str); 2] = [
    (temporal::NEXT_DAY.id, "+"),
    (temporal::PREVIOUS_DAY.id, "-"),
];
/// A validated wall clock with a written offset.
pub const OFFSET_TEXT_ID: &str = temporal::OFFSET_TEXT.id;
/// Exact time zone name guard.
pub const RECORDED_ZONE_ID: &str = temporal::RECORDED_ZONE.id;
/// A calendar date built from three whole parts.
pub const DATE_FROM_PARTS_ID: &str = temporal::FROM_PARTS.id;
/// The strict and nullable steps for each explicit TIME format.
pub const CLOCK_MASKS: &[(TimeFormat, &str, &str)] = &[
    (
        TimeFormat::HourMinute,
        temporal::TIME_HM.id,
        temporal::TRY_TIME_HM.id,
    ),
    (
        TimeFormat::CompactHourMinute,
        temporal::TIME_COMPACT.id,
        temporal::TRY_TIME_COMPACT.id,
    ),
    (
        TimeFormat::HourMinutePeriod,
        temporal::TIME_PERIOD.id,
        temporal::TRY_TIME_PERIOD.id,
    ),
];
/// Strict YYYY-MM-DD date parsing.
pub const DATE_YMD_ID: &str = temporal::DATE_YMD.id;
/// YYYY-MM-DD date parsing with TRY_ rejections.
pub const TRY_DATE_YMD_ID: &str = temporal::TRY_DATE_YMD.id;
/// The amount check before a DATEADD interval is built.
pub const CHECK_AMOUNT_ID: &str = temporal::CHECK_AMOUNT.id;
/// Calendar unit, step and months or days per unit.
pub const DATE_SHIFTS: &[(&str, &str, i64)] = &[
    ("YEAR", temporal::ADD_YEAR.id, 12),
    ("QUARTER", temporal::ADD_QUARTER.id, 3),
    ("MONTH", temporal::ADD_MONTH.id, 1),
    ("WEEK", temporal::ADD_WEEK.id, 7),
    ("DAY", temporal::ADD_DAY.id, 1),
];

/// Clock boundary units and their shared TIME difference steps.
pub const CLOCK_DIFFERENCES: &[(&str, &str)] = &[
    ("HOUR", temporal::TIME_DIFF_HOUR.id),
    ("MINUTE", temporal::TIME_DIFF_MINUTE.id),
    ("SECOND", temporal::TIME_DIFF_SECOND.id),
    ("MILLISECOND", temporal::TIME_DIFF_MILLISECOND.id),
    ("MICROSECOND", temporal::TIME_DIFF_MICROSECOND.id),
];

/// Operand names a writer substitutes into a reader block to match that block's formula.
pub const STEP_HOLES: [&str; 4] = [
    "sqlbabel_step_0",
    "sqlbabel_step_1",
    "sqlbabel_step_2",
    "sqlbabel_step_3",
];

/// Integral epoch count scales and their timestamp steps.
pub const EPOCH_STEPS: &[(u8, &str)] = &[
    (0, temporal::EPOCH_SECONDS.id),
    (3, temporal::EPOCH_MILLISECONDS.id),
    (6, temporal::EPOCH_MICROSECONDS.id),
];

/// H3 disks with integer cells.
pub const DISK_ID: &str = crate::steps::_helpers::catalogue::spatial::DISK.id;
/// H3 disks with hexadecimal cells.
pub const DISK_STRINGS_ID: &str = crate::steps::_helpers::catalogue::spatial::DISK_STRINGS.id;

/// Compact, order-checked compact and uncompact, for integer and hexadecimal cells.
pub const CELL_STEPS: [[&str; 3]; 2] = [
    [
        crate::steps::_helpers::catalogue::spatial::COMPACT.id,
        crate::steps::_helpers::catalogue::spatial::COMPACT_ORDERED.id,
        crate::steps::_helpers::catalogue::spatial::UNCOMPACT.id,
    ],
    [
        crate::steps::_helpers::catalogue::spatial::COMPACT_STRINGS.id,
        crate::steps::_helpers::catalogue::spatial::COMPACT_ORDERED_STRINGS.id,
        crate::steps::_helpers::catalogue::spatial::UNCOMPACT_STRINGS.id,
    ],
];

/// Cell representation, overlap instead of center, and TRY semantics by polygon step.
pub const POLYGONS: &[(&str, (bool, bool, bool))] = &[
    (
        crate::steps::_helpers::catalogue::spatial::H3_POLYGON_TO_CELLS.id,
        (false, false, false),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_TRY_POLYGON_TO_CELLS.id,
        (false, false, true),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_COVERAGE.id,
        (false, true, false),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_TRY_COVERAGE.id,
        (false, true, true),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_POLYGON_TO_CELLS_STRINGS.id,
        (true, false, false),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_TRY_POLYGON_TO_CELLS_STRINGS.id,
        (true, false, true),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_COVERAGE_STRINGS.id,
        (true, true, false),
    ),
    (
        crate::steps::_helpers::catalogue::spatial::H3_TRY_COVERAGE_STRINGS.id,
        (true, true, true),
    ),
];

/// The order guard around a visible H3 set.
pub const ORDERED_ID: &str = crate::steps::_helpers::catalogue::spatial::ORDERED.id;

/// Count the cells at a bounded descendant resolution.
pub const CHILD_COUNT_ID: &str = crate::steps::_helpers::catalogue::spatial::CHILD_COUNT.id;
/// Membership in a bounded descendant list.
pub const CHILD_CONTAINS_ID: &str = crate::steps::_helpers::catalogue::spatial::CHILD_CONTAINS.id;
