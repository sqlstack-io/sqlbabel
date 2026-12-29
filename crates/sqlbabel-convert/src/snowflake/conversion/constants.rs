//! The conversion rules, each with the constructs it converts and its type conditions.

use crate::snowflake::conversion::models::{CallShape, SpellingPair, SpellingRule};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// A typed read of a zoned timestamp in a VARIANT.
pub(crate) const AS_TIMESTAMP_TZ: &str = "AS_TIMESTAMP_TZ";
pub const HASH_RULE: &str = "rule.hash";
/// The digits of HASH's result, NUMBER(19,0), a signed 64-bit integer.
pub const HASH_RESULT_PRECISION: u8 = 19;
/// The type of HASH and HASH_AGG.
pub(crate) const HASH_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: HASH_RESULT_PRECISION,
    scale: 0,
};
/// 2^64: HASH_AGG adds its rows' hashes modulo it.
pub(crate) const HASH_MODULUS: &str = "18446744073709551616";
/// MODE, the most frequent value.
pub const MODE_RULE: &str = "rule.mode";
pub(crate) const DIGEST_RULE: &str = "rule.approx_percentile";
pub(crate) const DIGEST: &str = "APPROX_PERCENTILE";
pub(crate) const DIGEST_ESTIMATE: &str = "APPROX_PERCENTILE_ESTIMATE";
pub(crate) const DIGEST_ACCUMULATE: &str = "APPROX_PERCENTILE_ACCUMULATE";
pub(crate) const HLL_ACCUMULATE: &str = "HLL_ACCUMULATE";
pub(crate) const TOP_K_RULE: &str = "rule.top_k";
pub(crate) const TOP_K: &str = "APPROX_TOP_K";
pub(crate) const TOP_K_ESTIMATE: &str = "APPROX_TOP_K_ESTIMATE";
pub(crate) const TOP_K_ACCUMULATE: &str = "APPROX_TOP_K_ACCUMULATE";
/// ANY_VALUE, any one of its group's values; DISTINCT changes nothing.
pub const ANY_VALUE_NAME: &str = "ANY_VALUE";
/// The aggregates the parser keeps as named calls that convert.
pub const NAMED_AGGREGATE_NAMES: &[&str] = &[
    "ACCUMULATE",
    "HLL",
    "APPROX_COUNT_DISTINCT",
    DIGEST,
    TOP_K,
    DIGEST_ESTIMATE,
    TOP_K_ESTIMATE,
    ANY_VALUE_NAME,
    "ARRAY_UNIQUE_AGG",
    "ARRAY_UNION_AGG",
    "COUNT_IF",
    "BOOLOR_AGG",
    "BOOLAND_AGG",
    "BOOLXOR_AGG",
    "BITAND_AGG",
    "BITOR_AGG",
    "BITXOR_AGG",
    "OBJECT_AGG",
    "MAX_BY",
    "MIN_BY",
    "MODE",
    "MEDIAN",
    "HASH_AGG",
    MULTI_COUNT,
];
/// COUNT of several values, which the parser keeps as a named call.
pub const MULTI_COUNT: &str = "COUNT";
/// The recorded type of ARRAY_POSITION.
pub const ARRAY_POSITION_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 9,
    scale: 0,
};
/// The function whose arrays hold only strings, so a lambda over them reads each as text.
pub const STRING_ARRAY_FUNCTION: &str = "SPLIT";
/// FILTER, which keeps an array's elements as they are.
pub const FILTER_FUNCTION: &str = "FILTER";
/// The parameter types a lambda over strings may declare.
pub const TEXT_PARAMETER_TYPES: &[&str] = &["var_char", "string", "text"];
/// The type name TO_DATE casts to.
pub const DATE_NAME: &str = "DATE";
/// The type name TO_TIMESTAMP_NTZ casts a DATE to.
pub const TIMESTAMP_NTZ_NAME: &str = "TIMESTAMP_NTZ(9)";
/// The node kind of a lambda.
pub const LAMBDA_KIND: &str = "lambda";
/// What a lambda parameter's DuckDB name starts with.
pub const LAMBDA_PARAMETER_PREFIX: &str = "lambda_";
/// What the DuckDB name of a lambda parameter holding a subquery's value starts with.
pub const SUBQUERY_PARAMETER_PREFIX: &str = "subquery_value_";
/// Built-in functions whose result can change between calls, which a subquery must not share.
pub const NONDETERMINISTIC_FUNCTIONS: &[&str] = &[
    "RANDOM",
    "RANDSTR",
    "UUID_STRING",
    "NORMAL",
    "UNIFORM",
    "ZIPF",
    "SEQ1",
    "SEQ2",
    "SEQ4",
    "SEQ8",
];
/// Why a subquery reading a lambda's parameter is refused where the conversion wraps it in one.
pub const SUBQUERY_READS_LAMBDA: &str = "a subquery that reads a lambda's parameter, which \
    DuckDB cannot bind inside the lambda, so it cannot be computed once outside it either";
/// Why a subquery calling a volatile function is refused where the conversion wraps it in a lambda.
pub const VOLATILE_SUBQUERY_IN_LAMBDA: &str = "a subquery calling a function whose result can \
    change between calls, inside a lambda DuckDB cannot bind it in; computing it once outside \
    could change how often it runs compared with Snowflake";
/// COUNT_IF alone accepts ordering. Keep it before the unordered suffix.
pub const WINDOWED_NAMED_AGGREGATES: &[&str] = &[
    "COUNT_IF",
    "HLL",
    "APPROX_COUNT_DISTINCT",
    DIGEST,
    TOP_K,
    ANY_VALUE_NAME,
    "ARRAY_UNIQUE_AGG",
    "ARRAY_UNION_AGG",
    "OBJECT_AGG",
    "MODE",
    "BOOLOR_AGG",
    "BOOLAND_AGG",
    "BOOLXOR_AGG",
    "BITAND_AGG",
    "BITOR_AGG",
    "BITXOR_AGG",
    "MEDIAN",
    "HASH_AGG",
];
/// Window aggregates Snowflake accepts only over an unordered window.
pub const UNORDERED_WINDOW_AGGREGATES: &[&str] = WINDOWED_NAMED_AGGREGATES.split_at(1).1;
/// Fractional digits in Snowflake VARIANT timestamp text.
pub const MILLISECOND_DIGITS: u8 = 3;
/// Fractional digits DuckDB's TIMESTAMP and TIMESTAMPTZ hold.
pub const MICROSECOND_DIGITS: u8 = 6;
/// The first date every DuckDB nanosecond timestamp on it can hold (DuckDB's range starts 1677-09-21).
pub const NANOSECOND_RANGE_START: (u16, u16, u16) = (1677, 9, 22);
/// The first date past DuckDB's nanosecond timestamp range (which ends on 2262-04-11).
pub const NANOSECOND_RANGE_END: (u16, u16, u16) = (2262, 4, 11);
/// The first day DuckDB's nanosecond timestamp range reaches, only from 00:12:43.145224192.
pub const NANOSECOND_FIRST_PARTIAL_DAY: (u16, u16, u16) = (1677, 9, 21);
/// Hours in a day.
pub const HOURS_PER_DAY: u16 = 24;
/// Minutes in an hour, and seconds in a minute.
pub const MINUTES_PER_HOUR: u16 = 60;
/// The largest UTC offset hour accepted in a timestamp literal.
pub const MAX_OFFSET_HOURS: u16 = 14;
/// Characters of a ` ±HH:MM` offset suffix.
pub const OFFSET_WITH_COLON: usize = 7;
/// Characters of a ` ±HHMM` offset suffix.
pub const OFFSET_WITHOUT_COLON: usize = 6;
/// Fractional-second digits a Snowflake timestamp holds at most.
pub const MAX_FRACTION_DIGITS: usize = 9;
/// The length of `YYYY-MM-DD HH:MI`, a timestamp text without seconds.
pub const MINUTE_TEXT_LENGTH: usize = 16;
/// LEFT, RIGHT, SUBSTR and LENGTH.
pub const TEXT_POSITION: &str = "rule.text_position";
/// REPLACE and SPLIT_PART.
pub const TEXT_REPLACE: &str = "rule.text_replace";
pub const TEXT_TRANSLATE: &str = "rule.text_translate";
/// LATERAL FLATTEN.
pub const FLATTEN_RULE: &str = "rule.flatten";
/// START WITH ... CONNECT BY PRIOR as a recursive CTE.
pub const HIERARCHY_RULE: &str = "rule.hierarchy";
/// The pseudo-column of a row's depth in a CONNECT BY walk.
pub(crate) const HIERARCHY_LEVEL: &str = "LEVEL";
/// The prefix of the hidden columns a CONNECT BY walk carries.
pub(crate) const HIERARCHY_COLUMN_PREFIX: &str = "SQLBABEL$HIERARCHY_";
/// The recursive CTE of a CONNECT BY walk.
pub(crate) const HIERARCHY_WALK: &str = "SQLBABEL$WALK";
/// The parent row of a CONNECT BY step.
pub(crate) const HIERARCHY_PRIOR: &str = "SQLBABEL$PRIOR";
/// The depth past which a CONNECT BY walk raises rather than grow without end; never truncates.
pub(crate) const HIERARCHY_MAX_DEPTH: u32 = 10_000;
/// How deep a tree may nest for conversion, which recurses once per level, flat chains included.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MAX_TREE_DEPTH: usize = 512;
/// The same on WebAssembly, whose stack is far smaller.
#[cfg(target_arch = "wasm32")]
pub(crate) const MAX_TREE_DEPTH: usize = 128;
/// The tag of the raise past `HIERARCHY_MAX_DEPTH`.
pub(crate) const HIERARCHY_DEPTH_TAG: &str = "connect_by_depth";
/// Tree nodes holding a query, refused in a hierarchical query's projection and ordering.
pub(crate) const HIERARCHY_NESTED_QUERIES: &[&str] = &[
    "subquery",
    "select",
    "union",
    "intersect",
    "except",
    "exists",
    "with",
];
/// PIVOT in FROM as a grouped aggregate of each listed key.
pub const PIVOT_RULE: &str = "rule.pivot";
/// Greedy runs and ordered spans of classified rows.
pub const MATCH_RUNS: &str = "rule.match_runs";
/// Filling gaps in a series within each partition.
pub const RESAMPLE_RULE: &str = "rule.resample";
/// Similarity endpoints without exporting Snowflake's sketch representation.
pub const MINHASH_RULE: &str = "rule.minhash_endpoints";
/// The aggregates a PIVOT converts, each as itself over the rows of one key.
pub(crate) const PIVOT_AGGREGATES: &[&str] = &["SUM", "MAX", "MIN", "COUNT", "AVG"];
/// TABLE(GENERATOR(ROWCOUNT => n)) and its sequence functions.
pub const GENERATOR_RULE: &str = "rule.generator";
/// The table function GENERATOR.
pub(crate) const GENERATOR_NAME: &str = "GENERATOR";
/// CHR, whose literal code point a SPLIT_TO_TABLE delimiter may give.
pub(crate) const CHR_NAME: &str = "CHR";
/// SYSDATE, which reads the clock in UTC whatever the session's time zone.
pub(crate) const SYSDATE_NAME: &str = "SYSDATE";
/// The fewest values a tuple IN compares; one value is a plain IN.
pub(crate) const TUPLE_IN_MINIMUM_VALUES: usize = 2;
/// The column a generator's rows carry their sequence number in, read only by sequence functions.
pub(crate) const GENERATOR_SEQUENCE_COLUMN: &str = "SQLBABEL$GENERATOR_SEQUENCE";
/// An input row identity for counting lateral SEQs, never exposed as their values.
pub(crate) const LATERAL_INPUT_ID: &str = "SQLBABEL$LATERAL_INPUT_ID";
/// The largest ROWCOUNT whose sequence numbers a recording shows gap-free.
pub(crate) const GENERATOR_MAX_ROWS: u64 = 100_000;
/// LATERAL SPLIT_TO_TABLE.
pub const SPLIT_TO_TABLE_RULE: &str = "rule.split_to_table";
/// The columns SPLIT_TO_TABLE brings into scope; SEQ is read separately in null tests and counts.
pub const SPLIT_TO_TABLE_COLUMNS: &[(&str, SnowflakeType)] = &[
    (
        "INDEX",
        SnowflakeType::Number {
            precision: 38,
            scale: 0,
        },
    ),
    ("VALUE", SnowflakeType::Varchar),
];
/// The serialised name of a LATERAL source.
pub const LATERAL_KEY: &str = "lateral";
/// The columns FLATTEN brings into scope; SEQ is read separately in null tests and counts.
pub const FLATTEN_COLUMNS: &[(&str, SnowflakeType)] = &[
    (
        "INDEX",
        SnowflakeType::Number {
            precision: 38,
            scale: 0,
        },
    ),
    ("KEY", SnowflakeType::Varchar),
    ("PATH", SnowflakeType::Varchar),
    ("VALUE", SnowflakeType::SemiStructured),
    ("THIS", SnowflakeType::SemiStructured),
];
/// LISTAGG WITHIN GROUP.
pub const LISTAGG_RULE: &str = "rule.listagg";
/// PERCENTILE_CONT and PERCENTILE_DISC WITHIN GROUP.
pub const PERCENTILE_RULE: &str = "rule.percentile";
/// A percentile fraction's denominator: fractions are literal thousandths.
pub const PERCENTILE_DECIMALS: u32 = 1000;
/// Decimal digits a percentile fraction may have.
pub const PERCENTILE_FRACTION_DIGITS: usize = 3;
/// Digits PERCENTILE_CONT adds to its key's precision and scale.
pub const PERCENTILE_EXTRA_DIGITS: u8 = 3;
/// The widest NUMBER a PERCENTILE_CONT result may have.
pub const PERCENTILE_MAX_PRECISION: u8 = 38;
/// ILIKE with a non-ASCII literal pattern, by lower-casing both sides.
pub const ILIKE_FOLDING: &str = "rule.ilike_folding";
pub const TEXT_INITCAP: &str = "rule.text_initcap";
pub const TEXT_CHR: &str = "rule.text_chr";
pub const TEXT_HEX: &str = "rule.text_hex";
pub const TEXT_HEX_DECODE: &str = "rule.text_hex_decode";
/// TRY_BASE64_DECODE_BINARY, its bytes read by HEX_ENCODE, TO_VARCHAR with UTF-8 and SUBSTR.
pub const BASE64_BINARY: &str = "rule.base64_binary";
/// The function whose bytes the base64 rule reads.
pub(crate) const BASE64_DECODER: &str = "TRY_BASE64_DECODE_BINARY";
/// TO_BOOLEAN and TRY_TO_BOOLEAN of text.
pub const TO_BOOLEAN_RULE: &str = "rule.to_boolean";
/// MOD and % of NUMBERs.
pub const DECIMAL_MODULO: &str = "rule.decimal_modulo";
/// Statement clock functions, including UTC SYSDATE.
pub const STATEMENT_CLOCKS: &[&str] = &[
    "fn:CURRENT_DATE",
    "fn:CURRENT_TIMESTAMP",
    "fn:CURRENT_TIME",
    "fn:LOCALTIME",
    "fn:LOCALTIMESTAMP",
    "fn:GETDATE",
    "fn:SYSTIMESTAMP",
    "fn:SYSDATE",
];
/// Statement clock conversion.
pub const CURRENT_TIME_RULE: &str = "rule.current_time";
/// Casting text to TIME.
pub const CAST_TEXT_TIME: &str = "rule.cast_text_time";
/// Casting TIME to TIME and to text.
pub const TIME_CAST: &str = "rule.time_cast";
/// TIME arithmetic and parts.
pub const TIME_ARITHMETIC: &str = "rule.time_arithmetic";
/// GROUP BY ALL.
pub const GROUP_BY_ALL_RULE: &str = "rule.group_by_all";
/// GROUP BY a select alias that names no FROM column.
pub const GROUP_BY_ALIAS_RULE: &str = "rule.group_by_alias";
/// A DATE or naive timestamp plus or minus an interval literal.
pub const INTERVAL_ARITHMETIC: &str = "rule.interval_arithmetic";
/// Why GROUP BY ALL with every SELECT item an aggregate is refused: no recording shows its rows.
pub const GROUP_BY_ALL: &str = "GROUP BY ALL where every SELECT item is an aggregate";
/// Node kinds that are aggregates, outside a window.
pub const AGGREGATE_KINDS: &[&str] = &[
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "aggregate_function",
    "within_group",
];
/// Node kinds GROUP BY ALL refuses in a SELECT item.
pub const GROUP_BY_ALL_REFUSED_KINDS: &[&str] = &["window_function", "subquery", "exists"];
/// The node kind of a star.
pub const STAR_KIND: &str = "star";
/// Why an interval is refused.
pub const INTERVAL_REFUSAL: &str = "an INTERVAL outside whole months, days, hours, minutes or seconds, YEAR TO MONTH or microsecond-exact DAY TO SECOND";
/// The fields an interval literal the conversion reads may set.
pub const INTERVAL_FIELDS: &[&str] = &["this", "unit"];
/// The parser's kind of an interval unit written as one word, such as `DAY`.
pub const INTERVAL_SIMPLE_UNIT: &str = "simple";
/// The parser's kind of a range of interval fields, such as `DAY TO SECOND`.
pub const INTERVAL_SPAN: &str = "span";
/// The first month count requiring another year in a normalized interval.
pub const MONTHS_PER_YEAR: u32 = 12;
/// The most digits an interval literal's amount may have, so it fits a BIGINT unit count.
pub const INTERVAL_MAX_DIGITS: usize = 9;
/// The precision of a naive timestamp plus or minus an interval, whatever the timestamp's own.
pub const INTERVAL_TIMESTAMP_PRECISION: u8 = 9;
/// The node kind of an interval.
pub const INTERVAL_KIND: &str = "interval";
/// Interval units as written, singular and plural in upper case, and the DATEADD unit each is.
pub const INTERVAL_UNITS: &[(&[&str], &str)] = &[
    (&["MONTH", "MONTHS"], "MONTH"),
    (&["DAY", "DAYS"], "DAY"),
    (&["HOUR", "HOURS"], "HOUR"),
    (&["MINUTE", "MINUTES"], "MINUTE"),
    (&["SECOND", "SECONDS"], "SECOND"),
];
/// The interval units added to a DATE that keep it a DATE.
pub const INTERVAL_DATE_UNITS: &[&str] = &["DAY", "MONTH"];
/// TO_TIME and TIME of a naive timestamp.
pub const TIMESTAMP_TIME_RULE: &str = "rule.timestamp_time";
/// TO_TIME and TRY_TO_TIME of text.
pub const TEXT_TO_TIME_RULE: &str = "rule.text_to_time";
/// Date, time and timestamp constructors.
pub const FROM_PARTS: &str = "rule.from_parts";
pub(crate) const FROM_PARTS_CONSTRUCTS: &[&str] = &[
    "fn:DATE_FROM_PARTS",
    "fn:TIME_FROM_PARTS",
    "fn:TIMESTAMP_FROM_PARTS",
    "fn:TIMESTAMP_LTZ_FROM_PARTS",
    "fn:TIMESTAMP_NTZ_FROM_PARTS",
    "fn:TIMESTAMP_TZ_FROM_PARTS",
];
/// Named aggregates.
pub const NAMED_AGGREGATES: &str = "rule.named_aggregates";
/// MAX_BY and MIN_BY.
pub const VALUE_AT_EXTREME_KEY: &str = "rule.value_at_extreme_key";
/// ARRAY_POSITION.
pub const ARRAY_POSITION_RULE: &str = "rule.array_position";
/// ARRAY_CAT.
pub const ARRAY_CAT_RULE: &str = "rule.array_cat";
/// ARRAY_COMPACT.
pub const ARRAY_COMPACT_RULE: &str = "rule.array_compact";
/// GET with a computed index or key.
pub const VARIANT_COMPUTED_GET: &str = "rule.variant_computed_get";
/// PARSE_JSON of a VARIANT.
pub const PARSE_JSON_VARIANT: &str = "rule.parse_json_variant";
/// FILTER and TRANSFORM with a lambda.
pub const LAMBDA_RULE: &str = "rule.lambda";
/// VARIANT equality with text and integers.
pub const VARIANT_EQUALITY: &str = "rule.variant_equality";
/// REDUCE.
pub const REDUCE_RULE: &str = "rule.reduce";
/// Text compared with a NUMBER.
pub const TEXT_NUMBER_COMPARISON: &str = "rule.text_number_comparison";
/// PARTITION BY a VARIANT.
pub const VARIANT_PARTITION: &str = "rule.variant_partition";
/// DATE_PART of zoned timestamps.
pub const ZONED_PARTS: &str = "rule.zoned_parts";
/// DATE_TRUNC, DATEADD and DATEDIFF of TIMESTAMP_TZ values known to hold the UTC offset.
pub const UTC_OFFSET_ARITHMETIC: &str = "rule.utc_offset_arithmetic";
/// TO_DATE of dates and timestamps.
pub const TO_DATE_TEMPORAL: &str = "rule.to_date_temporal";
/// TO_TIMESTAMP and TO_TIMESTAMP_NTZ of dates and naive timestamps.
pub const TO_TIMESTAMP_TEMPORAL: &str = "rule.to_timestamp_temporal";
/// CONVERT_TIMEZONE with zone columns.
pub const ZONE_COLUMNS: &str = "rule.zone_columns";
/// MOD and % with a FLOAT and a literal divisor.
pub const FLOAT_MODULO: &str = "rule.float_modulo";
/// LIKE, NOT LIKE and ILIKE.
pub const LIKE: &str = "rule.like";
/// REGEXP_LIKE, REGEXP_REPLACE and REGEXP_SUBSTR.
pub const REGEXP: &str = "rule.regexp";
/// The POSIX class `[:space:]` in a REGEXP pattern.
pub const REGEXP_POSIX_SPACE: &str = "rule.regexp_posix_space";
/// REGEXP_LIKE with the parameters c, i and s.
pub const REGEXP_PARAMETERS: &str = "rule.regexp_parameters";
/// The POSIX class read alike by Snowflake and RE2, after its opening bracket.
pub const POSIX_SPACE_CLASS: &str = ":space:]";
/// The type of LENGTH.
pub const LENGTH_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 18,
    scale: 0,
};
/// Regular-expression shorthand classes Snowflake and RE2 both read as ASCII classes.
pub const REGEXP_SHORTHANDS: &str = "dDsSwW";
/// The REGEXP functions that read lazy quantifiers and `\n` as recorded.
pub const REGEXP_EXTRACTING_FUNCTIONS: &[&str] = &[
    "REGEXP_SUBSTR",
    "REGEXP_SUBSTR_ALL",
    "REGEXP_COUNT",
    "REGEXP_INSTR",
];
/// The escapes REGEXP_SUBSTR reads as a line feed, a tab and a carriage return.
pub const REGEXP_CONTROL_ESCAPES: &str = "ntr";
/// DATE_PART, EXTRACT and the single-part functions.
pub const DATE_PART_RULE: &str = "rule.date_part";
/// DATE_TRUNC, DATEADD and DATEDIFF.
pub const DATE_ARITHMETIC: &str = "rule.date_arithmetic";
/// CONVERT_TIMEZONE.
pub const TIME_ZONE_CONVERSION: &str = "rule.convert_timezone";
/// TO_TIMESTAMP, TO_TIMESTAMP_NTZ, TO_DATE and their TRY_ forms.
pub const TEXT_TO_TIMESTAMP_RULE: &str = "rule.to_timestamp";
/// TO_TIMESTAMP of a NUMBER with a scale: seconds with a fraction.
pub const DECIMAL_EPOCH_RULE: &str = "rule.to_timestamp_decimal";
/// LPAD and RPAD.
pub const TEXT_PAD: &str = "rule.text_pad";
/// IS DISTINCT FROM and IS NOT DISTINCT FROM.
pub const NULL_SAFE_COMPARISON: &str = "rule.null_safe_comparison";
/// ABS.
pub const NUMERIC_FUNCTION: &str = "rule.abs";
/// DECODE.
pub const DECODE_RULE: &str = "rule.decode";
/// ZEROIFNULL.
pub const ZERO_IF_NULL_RULE: &str = "rule.zeroifnull";
/// ROUND, CEIL, FLOOR and TRUNC.
pub const ROUNDING: &str = "rule.rounding";
/// SIGN.
pub const SIGN_RULE: &str = "rule.sign";
/// TO_CHAR and TO_VARCHAR of a NUMBER or FLOAT with a fixed-point format.
pub const NUMBER_TEXT_FORMAT: &str = "rule.number_text_format";
/// Parsing grouped decimal text using a literal format.
pub const GROUPED_NUMBER: &str = "rule.grouped_number";
pub(crate) const GROUPED_NUMBER_CONSTRUCTS: &[&str] = &[
    "fn:TO_NUMBER",
    "fn:TO_NUMERIC",
    "fn:TO_DECIMAL",
    "fn:TRY_TO_NUMBER",
    "fn:TRY_TO_NUMERIC",
    "fn:TRY_TO_DECIMAL",
];
/// Recorded comma-separated decimal format.
pub const GROUPED_NUMBER_MASK: &str = "9,999.9";
/// Recorded currency format for TRY_TO_NUMBER and its aliases.
pub const CURRENCY_NUMBER_MASK: &str = "$9,999.99";
/// REPEAT of text.
pub const TEXT_REPEAT: &str = "rule.text_repeat";
/// Binary encodings and text digests.
pub const ENCODING_RULE: &str = "rule.encoding";
/// Character codes, text editing, tokenization and phonetic keys.
pub const TEXT_SCALAR: &str = "rule.text_scalar";
/// The range of exact factorials fits NUMBER(37,0).
pub const FACTORIAL_RULE: &str = "rule.factorial";
/// Number of digits in 33!, the largest factorial Snowflake accepts.
pub(crate) const FACTORIAL_PRECISION: u8 = 37;
/// Numbered equal-width intervals with overflow buckets on either side.
pub const BUCKET_RULE: &str = "rule.width_bucket";
/// Bit aggregate with distinct integer semantics.
pub(crate) const BITXOR_AGG_NAME: &str = "BITXOR_AGG";
/// Binary left shift function.
pub(crate) const BITSHIFTLEFT_NAME: &str = "BITSHIFTLEFT";
/// Bitwise function that widens the output by one digit.
pub(crate) const BITOR_NAME: &str = "BITOR";
/// Pad the high end of the byte string.
pub(crate) const PAD_LEFT: &str = "LEFT";
/// BITAND, BITOR and BITXOR.
pub const BITWISE: &str = "rule.bitwise";
pub(crate) const BITMAP_RULE: &str = "rule.bitmap_read";
pub(crate) const BITMAP_COUNT: &str = "BITMAP_COUNT";
pub(crate) const BITMAP_ARRAY: &str = "BITMAP_TO_ARRAY";
pub(crate) const BITMAP_BUCKET: &str = "BITMAP_BUCKET_NUMBER";
pub(crate) const BITMAP_BUILD: &str = "BITMAP_CONSTRUCT_AGG";
pub(crate) const BITMAP_CONSTRUCTS: &[&str] = &[
    "fn:BITMAP_COUNT",
    "fn:BITMAP_TO_ARRAY",
    "fn:BITMAP_CONSTRUCT_AGG",
    "fn:BITMAP_AND_AGG",
    "fn:BITMAP_OR_AGG",
    "fn:BITMAP_AND",
    "fn:BITMAP_OR",
];
/// Boolean functions round before testing for zero, unlike their aggregate counterparts.
pub const BOOL_SCALAR: &str = "rule.boolean_scalar";
/// Positions per Snowflake bitmap bucket.
pub(crate) const BITMAP_WIDTH: i32 = 32_768;
/// Result precision recorded for bit aggregates of single-digit FLOAT inputs.
pub(crate) const BIT_FLOAT_PRECISION: u8 = 2;
/// Whole digits after reading a VARCHAR as NUMBER(18,5).
pub(crate) const BIT_TEXT_PRECISION: u8 = 13;
/// Precision of the relative position in a bitmap.
pub(crate) const POSITION_PRECISION: u8 = 5;
/// Precision Snowflake reports for BITMAP_ABSOLUTE_POSITION with a literal NULL bucket.
pub(crate) const NULL_BUCKET_PRECISION: u8 = 23;
/// TRY_TO_DATE with a literal format.
pub const DATE_FORMAT_RULE: &str = "rule.date_format";
/// TRY_TO_TIMESTAMP_NTZ with a literal format.
pub const TIMESTAMP_FORMAT_RULE: &str = "rule.timestamp_format";
/// The function DATE(x) converts as.
pub const TO_DATE_NAME: &str = "TO_DATE";
/// TO_TIMESTAMP_NTZ, whose reading of a wall time TO_TIMESTAMP_LTZ shares.
pub const TO_TIMESTAMP_NTZ_NAME: &str = "TO_TIMESTAMP_NTZ";
/// TRY_PARSE_JSON, whose text no JSON reader can finish is NULL.
pub const TRY_PARSE_JSON_NAME: &str = "TRY_PARSE_JSON";
/// The type name of a cast to VARIANT.
pub const VARIANT_NAME: &str = "VARIANT";
/// PARSE_JSON and TRY_PARSE_JSON.
pub const PARSE_JSON_RULE: &str = "rule.parse_json";
/// GET_PATH with a text path.
pub const GET_PATH_NAME: &str = "GET_PATH";
/// Paths into a VARIANT: `v:a.b[0]`, `v[0]`, GET, GET_PATH and GET_IGNORE_CASE.
pub const VARIANT_PATH: &str = "rule.variant_path";
/// Literal and computed reads from a VARIANT.
pub const VARIANT_PATH_SPEC: crate::snowflake::conversion::models::RuleSpec =
    crate::snowflake::conversion::models::RuleSpec {
        id: VARIANT_PATH,
        constructs: &[
            "node:j_s_o_n_extract",
            "node:subscript",
            "fn:GET",
            "fn:GET_PATH",
            "fn:JSON_EXTRACT_PATH_TEXT",
            "fn:GET_IGNORE_CASE",
        ],
        conditions: "JSON_EXTRACT_PATH_TEXT parses a JSON document, follows a computed path and returns the selected value as text. GET accepts literal keys including empty and escaped keys. A literal integer index outside 0 through 2147483647 raises 1852. A nonnegative integer literal passed as the entire GET_PATH path raises 100073. A VARIANT and a literal path of keys and whole-number indexes, keys without quotes or backslashes; a missing step is SQL NULL. Computed GET_PATH accepts plain names, double-quoted bracket keys of ASCII letters, digits, spaces or underscores, and nonnegative indexes of up to nine digits without leading zeros. GET_IGNORE_CASE reads an unsigned integer literal as a decimal object key and preserves FLOAT fields. It prefers the exact key, else the one ASCII-case match. Unsupported computed paths, ambiguous matches and non-ASCII lookups raise under json_fidelity.",
        failures: &[sqlbabel_diagnostics::failures::models::FailureMode {
            kind: sqlbabel_diagnostics::failures::models::ErrorKind::InvalidArgument,
            snowflake: &[
                sqlbabel_diagnostics::failures::constants::INVALID_FIELD_PATH,
                sqlbabel_diagnostics::failures::constants::INVALID_EXTRACTION_PATH,
            ],
        }],
    };
/// TYPEOF of a VARIANT.
pub const VARIANT_TYPE_NAME: &str = "rule.variant_typeof";
/// ROUND's rounding mode to the nearest even digit.
pub const HALF_TO_EVEN: &str = "HALF_TO_EVEN";
pub(crate) const HALF_UP: &str = "HALF_UP";
pub(crate) const CURRENT_TIME_NAME: &str = "CURRENT_TIME";
/// ROUND's rounding mode away from zero, its default.
pub const HALF_AWAY_FROM_ZERO: &str = "HALF_AWAY_FROM_ZERO";
/// The argument count of ROUND with a rounding mode.
pub const ROUND_WITH_MODE_ARGUMENTS: usize = 3;
/// The node kind of a NULL literal.
pub const NULL_KIND: &str = "null";
/// Functions whose timestamp result Snowflake was recorded widening to nanoseconds.
pub const WIDENING_DATE_ADDS: &[&str] = &["DATEADD", "TIMEADD", "TIMESTAMPADD"];
/// SYSTEM$TYPEOF with its storage suffix removed by REGEXP_REPLACE.
pub const SYSTEM_TYPE_NAME: &str = "rule.system_typeof";
/// SYSTEM$TYPEOF, the static type of an expression with a storage suffix such as `[SB1]`.
pub const SYSTEM_TYPEOF_NAME: &str = "SYSTEM$TYPEOF";
/// The REGEXP_REPLACE pattern that removes SYSTEM$TYPEOF's storage suffix.
pub const STORAGE_SUFFIX_PATTERN: &str = r"\[.*\]$";
/// IS_NULL_VALUE, STRIP_NULL_VALUE and TO_JSON of a VARIANT.
pub const VARIANT_INSPECT: &str = "rule.variant_inspect";
/// Casts of a VARIANT to scalar types.
pub const VARIANT_CAST: &str = "rule.variant_cast";
/// A direct scalar read of a structured JSON cast.
pub const STRUCTURED_READ: &str = "rule.structured_read";
/// Structured cast and read sites.
pub(crate) const STRUCTURED_CONSTRUCTS: &[&str] = &[
    "fn:ARRAY_CONSTRUCT_STRUCTURED",
    "fn:OBJECT_CONSTRUCT_KEEP_NULL_STRUCTURED",
    "node:cast",
    "node:subscript",
    "node:j_s_o_n_extract",
    "fn:ARRAY_SIZE",
    "fn:MAP_SIZE",
];
/// Maps of text keys and whole numbers.
pub(crate) const MAP_RULE: &str = "rule.map_operations";
/// Operations on constructed maps.
pub(crate) const MAP_CONSTRUCTS: &[&str] = &[
    "fn:MAP_SIZE",
    "fn:MAP_CONSTRUCT",
    "fn:MAP_CAT",
    "fn:MAP_KEYS",
    "fn:MAP_ENTRIES",
    "fn:MAP_CONTAINS_KEY",
    "fn:MAP_INSERT",
    "fn:MAP_DELETE",
    "fn:MAP_PICK",
];
/// TO_VARCHAR of a VARIANT.
pub const VARIANT_TO_VARCHAR: &str = "rule.variant_to_varchar";
/// The one text function recordings show writing a VARIANT.
pub const VARIANT_TEXT_FUNCTION: &str = "TO_VARCHAR";
/// The alias of the query whose VARIANT result columns are written for output.
pub const OUTPUT_ALIAS: &str = "\"_sqlbabel_output\"";
/// The object constructor that keeps NULL values as JSON null.
pub const KEEP_NULL_CONSTRUCTOR: &str = "OBJECT_CONSTRUCT_KEEP_NULL";
/// The constructor an object constant `{...}` converts as.
pub const OBJECT_CONSTRUCTOR: &str = "OBJECT_CONSTRUCT";
/// The node kind of an object constant `{...}`.
pub const OBJECT_CONSTANT_KIND: &str = "map_func";
/// The node kind of a bracket array literal.
pub const ARRAY_LITERAL_KIND: &str = "array_func";
/// A call to a scalar project function.
pub const PROJECT_FUNCTION_CALL: &str = "rule.project_function_call";
/// Pure message construction and placeholder removal, without delivery.
pub const NOTIFICATION: &str = "rule.notification";
pub const NOTIFICATION_SPEC: crate::snowflake::conversion::models::RuleSpec =
    crate::snowflake::conversion::models::RuleSpec {
        id: NOTIFICATION,
        constructs: &[
            "fn:SNOWFLAKE.NOTIFICATION.TEXT_PLAIN",
            "fn:SNOWFLAKE.NOTIFICATION.TEXT_HTML",
            "fn:SNOWFLAKE.NOTIFICATION.SANITIZE_WEBHOOK_CONTENT",
        ],
        conditions: "Read a literal notification as JSON, or check the envelope for NULL. SANITIZE_WEBHOOK_CONTENT redacts the recorded webhook secret placeholder and raises for unknown webhook placeholders.",
        failures: &[],
    };
/// Python runtime XML functions, returning text in DuckDB.
pub const XML_RULE: &str = "rule.xml";
/// XML parsing is the only XML operation that raises for malformed documents.
pub const XML_SPEC: crate::snowflake::conversion::models::RuleSpec =
    crate::snowflake::conversion::models::RuleSpec {
        id: XML_RULE,
        constructs: &["fn:CHECK_XML", "fn:PARSE_XML", "fn:XMLGET", "fn:TO_XML"],
        conditions: "Python runtime. An XML document in text, with optional auto-conversion disabled, or a child element by tag and zero-based instance. TO_XML writes XML elements or generates typed tags from PARSE_JSON with simple ASCII keys, strings, booleans, integers and JSON nulls. A direct colon path, GET with a literal key or GET_PATH with a single plain key retains the XML type of a field in an object constructed solely from XML values. GET_IGNORE_CASE does not retain it. Document type declarations are unsupported.",
        failures: &[sqlbabel_diagnostics::failures::models::FailureMode {
            kind: sqlbabel_diagnostics::failures::models::ErrorKind::XmlParse,
            snowflake: &[sqlbabel_diagnostics::failures::constants::XML_NOT_PARSED],
        }],
    };
pub const XML_CHECK: &str = "__SQLBABEL_CHECK_XML";
pub const XML_PARSE: &str = "__SQLBABEL_PARSE_XML";
pub const XML_GET: &str = "__SQLBABEL_XMLGET";
pub const XML_TEXT: &str = "__SQLBABEL_XML_TEXT";
pub const XML_GENERATE: &str = "__SQLBABEL_XML_GENERATE";
pub const XML_JSON: &str = "__SQLBABEL_XML_JSON";
pub const SHA2_HANDLER: &str = "__SQLBABEL_SHA2";
pub const DIGEST_SIGNATURE: (&str, &[&str]) = (SHA2_HANDLER, &["VARCHAR", "BIGINT"]);
pub const XML_SIGNATURES: &[(&str, &[&str])] = &[
    (XML_CHECK, &["VARCHAR"]),
    (XML_PARSE, &["VARCHAR", "BOOLEAN"]),
    (XML_GET, &["VARCHAR", "VARCHAR", "BIGINT"]),
    (XML_TEXT, &["VARCHAR"]),
    (XML_GENERATE, &["VARCHAR"]),
    (XML_JSON, &["VARCHAR"]),
];
/// The relation a SQL function body reads its parameters from.
pub const PARAMETERS_RELATION: &str = "__SQLBABEL_PARAMETERS";
/// The alias of a converted function body in its macro.
pub const BODY_ALIAS: &str = "\"__sqlbabel_body\"";
/// The wrapper Snowflake calls table functions in FROM through.
pub const TABLE_WRAPPER: &str = "TABLE";
/// The DuckDB type semi-structured values are held in.
pub const SEMI_STRUCTURED_HOLDING: &str = "JSON";
/// The lambda parameter a simple CASE binds its computed operand and WHEN values to.
pub const CASE_SUBJECT: &str = "case_subject";
/// The lambda parameter NULLIFZERO binds a computed operand to: DuckDB's nullif pastes it twice.
pub const ZERO_TESTED: &str = "zero_tested";
/// OBJECT_PICK.
pub const OBJECT_PICK_RULE: &str = "rule.object_pick";
/// OBJECT_KEYS.
pub const OBJECT_KEYS_RULE: &str = "rule.object_keys";
/// ARRAY_CONSTRUCT.
pub const ARRAY_CONSTRUCT_RULE: &str = "rule.array_construct";
/// ARRAY_AGG WITHIN GROUP.
pub const ARRAY_AGG_RULE: &str = "rule.array_agg";
/// ARRAY_SIZE.
pub const ARRAY_SIZE_RULE: &str = "rule.array_size";
/// ARRAY_CONTAINS.
pub const ARRAY_CONTAINS_RULE: &str = "rule.array_contains";
/// ARRAY_CONSTRUCT_COMPACT.
pub const ARRAY_CONSTRUCT_COMPACT_RULE: &str = "rule.array_construct_compact";
/// ARRAY_TO_STRING.
pub const ARRAY_TO_STRING_RULE: &str = "rule.array_to_string";
/// SPLIT.
pub const SPLIT_RULE: &str = "rule.split";
/// PARSE_IP with a literal address family mode.
pub const PARSE_IP_RULE: &str = "rule.parse_ip";
/// Address parsing and its distinct source error.
pub const PARSE_IP_SPEC: crate::snowflake::conversion::models::RuleSpec =
    crate::snowflake::conversion::models::RuleSpec {
        id: PARSE_IP_RULE,
        constructs: &["fn:PARSE_IP"],
        conditions: "PARSE_IP of dotted IPv4 with an optional prefix, network-aligned IPv4 CIDR or canonical hexadecimal IPv6 without a prefix. Strict mode raises for invalid octets, permissive 1 returns an error object, and NULL mode returns NULL. Other spellings may raise json_fidelity.",
        failures: &[sqlbabel_diagnostics::failures::models::FailureMode {
            kind: sqlbabel_diagnostics::failures::models::ErrorKind::InvalidArgument,
            snowflake: &[sqlbabel_diagnostics::failures::constants::IP_PARSE_ERROR],
        }],
    };
/// PARSE_URL in permissive mode.
pub const PARSE_URL_RULE: &str = "rule.parse_url";
/// ARRAY_EXCEPT.
pub const ARRAY_EXCEPT_RULE: &str = "rule.array_except";
/// TO_VARIANT, and casts of text, booleans and whole numbers to VARIANT.
pub const TO_VARIANT_RULE: &str = "rule.to_variant";
/// IS_OBJECT, IS_ARRAY and IS_BOOLEAN.
pub const VARIANT_KIND_RULE: &str = "rule.variant_kind";
/// Predicates that inspect ordinary VARIANT kinds.
pub(crate) const VARIANT_KIND_CONSTRUCTS: &[&str] = &[
    "fn:IS_OBJECT",
    "fn:IS_ARRAY",
    "fn:IS_BOOLEAN",
    "fn:IS_DECIMAL",
    "fn:IS_INTEGER",
    "fn:IS_CHAR",
    "fn:IS_VARCHAR",
    "fn:IS_DOUBLE",
    "fn:IS_REAL",
];
/// IS_DATE, IS_TIME, IS_TIMESTAMP_* and IS_BINARY.
pub const VARIANT_TYPED_CHECK: &str = "rule.variant_typed_check";
/// The one column of the parameter row of a function without parameters.
pub const NO_PARAMETERS_COLUMN: &str = "\"__sqlbabel_no_parameters\"";
/// A project table function in FROM.
pub const PROJECT_TABLE_FUNCTION: &str = "rule.project_table_function";
/// The IS_ functions asking whether a VARIANT holds a typed value.
pub const TYPED_CHECKS: [&str; 7] = [
    "IS_DATE_VALUE",
    "IS_DATE",
    "IS_TIME",
    "IS_TIMESTAMP_NTZ",
    "IS_TIMESTAMP_LTZ",
    "IS_TIMESTAMP_TZ",
    "IS_BINARY",
];
/// A cast of a VARIANT to OBJECT or ARRAY.
pub const VARIANT_KIND_CAST: &str = "rule.variant_kind_cast";
/// Each IS_ function this module converts and the DuckDB JSON type it tests for.
pub const VARIANT_KINDS: [(&str, &str); 3] = [
    ("IS_OBJECT", "OBJECT"),
    ("IS_ARRAY", "ARRAY"),
    ("IS_BOOLEAN", "BOOLEAN"),
];
/// The cast targets a VARIANT may be checked against, and the DuckDB JSON type each requires.
pub const KIND_CAST_TARGETS: [(&str, &str); 2] = [("OBJECT", "OBJECT"), ("ARRAY", "ARRAY")];
/// OBJECT_DELETE.
pub const OBJECT_DELETE_RULE: &str = "rule.object_delete";
/// OBJECT_INSERT.
pub const OBJECT_INSERT_RULE: &str = "rule.object_insert";
/// OBJECT_CONSTRUCT and OBJECT_CONSTRUCT_KEEP_NULL.
pub const OBJECT_CONSTRUCT_RULE: &str = "rule.object_construct";
/// The two-argument form reads an instant rather than its local fields.
pub(crate) const CONVERT_TIMEZONE: &str = "CONVERT_TIMEZONE";
/// The zone from which CONVERT_TIMEZONE's three-argument form is covered.
pub const UTC_ZONE: &str = "UTC";
/// The recorded zone names always at offset zero, which read no region's rules.
pub const OFFSET_ZERO_ZONES: &[&str] = &[
    "UTC",
    "Etc/UTC",
    "UCT",
    "Etc/UCT",
    "GMT",
    "Etc/GMT",
    "GMT0",
    "Etc/GMT0",
    "GMT+0",
    "Etc/GMT+0",
    "GMT-0",
    "Etc/GMT-0",
    "Greenwich",
    "Etc/Greenwich",
    "Universal",
    "Etc/Universal",
    "Zulu",
    "Etc/Zulu",
];
/// Fractional-second digits a Snowflake timestamp holds at most, as a scale.
pub const MAX_FRACTION_DIGITS_U8: u8 = 9;
/// Digits a literal timestamp scale may have.
pub const SCALE_DIGITS: usize = 2;
/// Date and time parts with the precision of their recorded NUMBER(p,0) type.
pub const DATE_PARTS: &[(&str, u8)] = &[
    ("YEAR", 4),
    ("QUARTER", 2),
    ("MONTH", 2),
    ("WEEK", 2),
    ("WEEKISO", 2),
    ("DAY", 2),
    ("DAYOFWEEK", 2),
    ("DAYOFWEEKISO", 2),
    ("DAYOFYEAR", 4),
    ("YEAROFWEEK", 4),
    ("YEAROFWEEKISO", 4),
    ("HOUR", 2),
    ("MINUTE", 2),
    ("SECOND", 2),
    ("NANOSECOND", 9),
    ("EPOCH_SECOND", 18),
    ("EPOCH_MILLISECOND", 38),
    ("EPOCH_MICROSECOND", 38),
    ("EPOCH_NANOSECOND", 38),
];
/// LEAST and GREATEST.
pub const LEAST_GREATEST: &str = "rule.least_greatest";
/// STARTSWITH and ENDSWITH.
pub const TEXT_AFFIX: &str = "rule.text_affix";
/// CONTAINS.
pub const TEXT_CONTAINS: &str = "rule.contains";
/// MD5 of a text.
pub const TEXT_MD5: &str = "rule.md5";
/// EDITDISTANCE of two texts.
pub const EDIT_DISTANCE: &str = "rule.editdistance";
/// CHARINDEX and POSITION of one text in another.
pub const TEXT_SEARCH_POSITION: &str = "rule.charindex";
/// The recorded type of CHARINDEX and POSITION.
pub const TEXT_SEARCH_POSITION_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 9,
    scale: 0,
};
/// Casts between DATE and timestamp types.
pub const CAST_TEMPORAL: &str = "rule.cast_temporal";
/// Casts of VARCHAR to TIMESTAMP_NTZ, read as TO_TIMESTAMP_NTZ reads text.
pub const CAST_TEXT_TIMESTAMP: &str = "rule.cast_text_timestamp";
/// Casts of TIMESTAMP_TZ values known to be at +00:00 to TIMESTAMP_NTZ or DATE.
pub const CAST_UTC_ZONED: &str = "rule.cast_utc_zoned";
/// SUM of FLOAT.
pub const SUM_FLOAT: &str = "rule.sum_float";
/// Accept the target's order for unspecified or tied array elements.
pub const ARRAY_AGG_ANY_ORDER: &str = "array_agg_any_order";
/// Accept the target's order for tied strings.
pub const LISTAGG_ANY_ORDER: &str = "listagg_any_order";
/// Accept the target's arithmetic for FLOAT aggregates.
pub const FLOAT_SUM_ANY_ORDER: &str = "float_sum_any_order";
/// Accept losing timestamp digits beyond milliseconds in a VARIANT.
pub const VARIANT_TIMESTAMP_MILLIS: &str = "variant_timestamp_millis";
/// SELECT with its FROM, WHERE and projection.
pub const SELECT: &str = "rule.select";
/// SELECT DISTINCT.
pub const DISTINCT: &str = "rule.distinct";
/// A table or CTE in FROM.
pub const FROM_RELATION: &str = "rule.from_relation";
/// A subquery in FROM.
pub const FROM_SUBQUERY: &str = "rule.from_subquery";
/// LATERAL over a subquery.
pub const LATERAL_SUBQUERY: &str = "rule.lateral_subquery";
/// The name of a refused FROM source without one, while collecting refusals, before its position.
pub const OPAQUE_ALIAS_PREFIX: &str = "__SQLBABEL_OPAQUE_";
/// WITH.
pub const COMMON_TABLE: &str = "rule.common_table";
/// INNER, LEFT, RIGHT and FULL joins with ON.
pub const JOIN_ON: &str = "rule.join_on";
/// CROSS and comma joins.
pub const JOIN_CROSS: &str = "rule.join_cross";
/// WHERE.
pub const WHERE: &str = "rule.where";
/// GROUP BY.
pub const GROUP_BY: &str = "rule.group_by";
/// HAVING.
pub const HAVING: &str = "rule.having";
/// QUALIFY.
pub const QUALIFY: &str = "rule.qualify";
/// ORDER BY with Snowflake's NULL placement.
pub const ORDER_BY: &str = "rule.order_by";
/// LIMIT, TOP, FETCH and OFFSET.
pub const LIMIT: &str = "rule.limit";
/// `*` and `t.*`.
pub const STAR: &str = "rule.star";
/// Column references.
pub const COLUMN: &str = "rule.column";
/// Select-list aliases, and references to them.
pub const ALIAS: &str = "rule.alias";
/// UNION, UNION ALL, EXCEPT, MINUS and INTERSECT.
pub const SET_OPERATION: &str = "rule.set_operation";
/// UNION [ALL] BY NAME.
pub const UNION_BY_NAME: &str = "rule.union_by_name";
/// IN with a list.
pub const IN_LIST: &str = "rule.in_list";
/// IN with a subquery.
pub const IN_SUBQUERY: &str = "rule.in_subquery";
/// NOT IN with a subquery.
pub const NOT_IN_SUBQUERY: &str = "rule.not_in_subquery";
/// Accept DuckDB's NULL propagation in constant set branches.
pub const NOT_IN_CONSTANT_SET: &str = "not_in_constant_set";
/// Accept a result where Snowflake may reject a nullable subquery.
pub const NOT_IN_NULLABLE: &str = "not_in_nullable";
/// EXISTS.
pub const EXISTS: &str = "rule.exists";
/// Scalar subqueries.
pub const SCALAR_SUBQUERY: &str = "rule.scalar_subquery";
/// Numeric literals.
pub const NUMBER_LITERAL: &str = "rule.number_literal";
/// String, boolean and NULL literals.
pub const CONSTANT_LITERAL: &str = "rule.constant_literal";
/// Parentheses.
pub const PARENTHESES: &str = "rule.parentheses";
/// A comment attached to an expression.
pub const COMMENT: &str = "rule.comment";
/// Unary minus.
pub const NEGATE: &str = "rule.negate";
/// Unary plus.
pub const UNARY_PLUS: &str = "rule.unary_plus";
/// `+ - *` on NUMBER.
pub const DECIMAL_ARITHMETIC: &str = "rule.decimal_arithmetic";
/// `/` on NUMBER.
pub const DECIMAL_DIVISION: &str = "rule.decimal_division";
/// `+ - * /` with a FLOAT operand.
pub const FLOAT_ARITHMETIC: &str = "rule.float_arithmetic";
/// `= <> < <= > >=`.
pub const COMPARISON: &str = "rule.comparison";
/// A DATE compared with an ISO date string literal.
pub const DATE_LITERAL_COMPARISON: &str = "rule.date_literal_comparison";
/// A DATE compared with a TIMESTAMP_NTZ(9), the DATE read as its midnight.
pub const DATE_TIMESTAMP_COMPARISON: &str = "rule.date_timestamp_comparison";
/// A TIMESTAMP_NTZ above microseconds compared with a literal on a day outside DuckDB's nanosecond range.
pub const FAR_TIMESTAMP_COMPARISON: &str = "rule.far_timestamp_comparison";
/// AND, OR and NOT.
pub const LOGIC: &str = "rule.logic";
/// IS [NOT] NULL.
pub const IS_NULL: &str = "rule.is_null";
/// BETWEEN.
pub const BETWEEN: &str = "rule.between";
/// CASE.
pub const CASE: &str = "rule.case";
/// COALESCE, NVL and IFNULL.
pub const COALESCE: &str = "rule.coalesce";
/// IFF.
pub const IFF: &str = "rule.iff";
/// VARIANCE, VAR_POP and STDDEV of a NUMBER, exact and rounded half up to the recorded scale.
pub const VARIANCE_RULE: &str = "rule.variance";
/// The constructs whose DATE beside TIMESTAMP_NTZ comparisons are recorded.
pub(crate) const COMPARISON_CONSTRUCTS: &[&str] = &[
    "node:eq",
    "node:neq",
    "node:lt",
    "node:lte",
    "node:gt",
    "node:gte",
    "node:between",
];
/// Corrected third and fourth central moments on bounded half units.
pub const HIGHER_MOMENT: &str = "rule.higher_moment";
/// Sample excess kurtosis.
pub const KURTOSIS_NAME: &str = "KURTOSIS";
/// VARIANCE, VAR_POP and STDDEV of a FLOAT or text, with exact sums.
pub const VARIANCE_FLOAT_RULE: &str = "rule.variance_float";
/// COVAR_SAMP and COVAR_POP of NUMBER or FLOAT pairs, with exact sums.
pub const COVARIANCE_RULE: &str = "rule.covariance";
/// Regression inputs are counted or read only as complete pairs.
pub const REGRESSION_PAIR: &str = "rule.regression_pair";
/// Functions that use only complete numeric pairs.
pub(crate) const REGRESSION_CONSTRUCTS: &[&str] = &[
    "fn:REGR_VALX",
    "fn:REGR_VALY",
    "fn:REGR_COUNT",
    "fn:REGR_AVGX",
    "fn:REGR_AVGY",
    "fn:CORR",
    "fn:REGR_R2",
    "fn:REGR_SXX",
    "fn:REGR_SXY",
    "fn:REGR_SYY",
    "fn:REGR_SLOPE",
    "fn:REGR_INTERCEPT",
];
pub(crate) const REGR_COUNT: &str = "REGR_COUNT";
pub(crate) const REGR_R2: &str = "REGR_R2";
/// ADD_MONTHS of a DATE or timestamp: DATEADD of the rounded months, a month's last day kept.
pub const ADD_MONTHS_RULE: &str = "rule.add_months";
/// MONTHS_BETWEEN of DATEs and naive timestamps.
pub const MONTHS_BETWEEN_RULE: &str = "rule.months_between";
/// MONTHS_BETWEEN's recorded type.
pub const MONTHS_BETWEEN_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 27,
    scale: 6,
};
/// The month MONTHS_BETWEEN divides a partial month by: 31 days, in nanoseconds.
pub(crate) const MONTHS_BETWEEN_MONTH_NANOSECONDS: i128 = 31 * 86_400 * 1_000_000_000;
/// The DATEADD unit ADD_MONTHS moves by.
pub(crate) const MONTH_UNIT: &str = "MONTH";
/// NVL2 of a non-semi-structured value and two branches that unify without reading text.
pub const NVL2_RULE: &str = "rule.nvl2";
/// NULLIF.
pub const NULLIF: &str = "rule.nullif";
/// Casts between NUMBER and FLOAT.
pub const CAST_NUMERIC: &str = "rule.cast_numeric";
/// Casts to VARCHAR.
pub const CAST_TO_TEXT: &str = "rule.cast_to_text";
/// Display or compare UUID casts without losing short hexadecimal groups.
pub const CAST_UUID: &str = "rule.cast_uuid";
/// Casts between BOOLEAN and NUMBER.
pub const CAST_BOOLEAN: &str = "rule.cast_boolean";
/// CAST and TRY_CAST of text to NUMBER, FLOAT or BOOLEAN.
pub const CAST_PARSED_TEXT: &str = "rule.cast_parsed_text";
/// Casts of string literals.
pub const CAST_TEXT_LITERAL: &str = "rule.cast_text_literal";
/// Casts to the operand's own type, and of NULL.
pub const CAST_SAME_TYPE: &str = "rule.cast_same_type";
/// TRIM, LTRIM and RTRIM.
pub const TRIM: &str = "rule.trim";
/// UPPER and LOWER.
pub const CASE_MAPPING: &str = "rule.case_mapping";
/// `||` and CONCAT.
pub const CONCAT: &str = "rule.concat";
/// CONCAT_WS.
pub const CONCAT_WS: &str = "rule.concat_ws";
/// COUNT.
pub const COUNT: &str = "rule.count";
/// SUM.
pub const SUM: &str = "rule.sum";
/// AVG.
pub const AVERAGE: &str = "rule.average";
/// MIN and MAX.
pub const MIN_MAX: &str = "rule.min_max";
/// MIN and MAX of FLOAT.
pub const MIN_MAX_FLOAT: &str = "rule.min_max_float";
/// ROW_NUMBER, RANK and DENSE_RANK.
pub const WINDOW_RANKING: &str = "rule.window_ranking";
/// LAG and LEAD.
pub const WINDOW_OFFSET: &str = "rule.window_offset";
/// FIRST_VALUE and LAST_VALUE.
pub const WINDOW_FIRST_LAST: &str = "rule.window_first_last";
/// COUNT, SUM, MIN and MAX over a window.
pub const WINDOW_AGGREGATE: &str = "rule.window_aggregate";
/// The AVG spelling, which may rely on `numeric_range`.
pub const AVG_NAME: &str = "AVG";
/// The node kind of a plain call.
pub const CALL_KIND: &str = "function";
/// The node kind of `=`.
pub const EQUALITY_KIND: &str = "eq";
/// The node kind of a call written with a qualifier, such as `dev.shout(x)`.
pub const METHOD_CALL_KIND: &str = "method_call";
/// The call the RLIKE operator is converted as, proven by recorded RLIKE and REGEXP_LIKE pairs.
pub const REGEXP_LIKE_NAME: &str = "REGEXP_LIKE";
/// The replacement call whose delimited spans and replacement references have recorded semantics.
pub const REGEXP_REPLACE_NAME: &str = "REGEXP_REPLACE";
/// The node kind of an aggregate call.
pub const AGGREGATE_CALL_KIND: &str = "aggregate_function";
/// The node kinds holding expressions that do not aggregate the query around them: a window, a subquery, and the query of `IN (SELECT ...)`.
pub const UNAGGREGATING_KINDS: &[&str] = &["window_function", "subquery", "exists", "select"];
/// The node kinds of the aggregates the parser names by kind, and of an ordered-set aggregate.
pub const AGGREGATE_NODE_KINDS: &[&str] = &[
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "within_group",
    AGGREGATE_CALL_KIND,
];
/// Every call spelling a rule converts; each is exercised by recorded cases.
pub const CALL_SPELLINGS: &[SpellingRule] = &[
    SpellingRule {
        name: "COALESCE",
        node: "coalesce",
        shape: CallShape::Expressions,
        pair: None,
    },
    SpellingRule {
        name: "IFNULL",
        node: "coalesce",
        shape: CallShape::Renamed,
        pair: None,
    },
    SpellingRule {
        name: "NVL",
        node: "nvl",
        shape: CallShape::Fallback,
        pair: None,
    },
    SpellingRule {
        name: "IFF",
        node: "if_func",
        shape: CallShape::Conditional,
        pair: None,
    },
    SpellingRule {
        name: "UPPER",
        node: "upper",
        shape: CallShape::Unary,
        pair: None,
    },
    SpellingRule {
        name: "LOWER",
        node: "lower",
        shape: CallShape::Unary,
        pair: None,
    },
    SpellingRule {
        name: "TRIM",
        node: "trim",
        shape: CallShape::Trim,
        pair: None,
    },
    SpellingRule {
        name: "STARTSWITH",
        node: "starts_with",
        shape: CallShape::Affix,
        pair: None,
    },
    SpellingRule {
        name: "ENDSWITH",
        node: "ends_with",
        shape: CallShape::Affix,
        pair: None,
    },
    SpellingRule {
        name: "SUBSTR",
        node: "substring",
        shape: CallShape::Substring,
        pair: None,
    },
    SpellingRule {
        name: "SUBSTRING",
        node: "substring",
        shape: CallShape::Substring,
        pair: None,
    },
    SpellingRule {
        name: "LENGTH",
        node: "length",
        shape: CallShape::Unary,
        pair: None,
    },
    SpellingRule {
        name: "LEN",
        node: "length",
        shape: CallShape::Unary,
        pair: Some(LEN_PAIR),
    },
    SpellingRule {
        name: "DATEDIFF",
        node: "date_diff",
        shape: CallShape::Difference,
        pair: None,
    },
    SpellingRule {
        name: "TIMEDIFF",
        node: "date_diff",
        shape: CallShape::Difference,
        pair: Some(TIMEDIFF_PAIR),
    },
    SpellingRule {
        name: "TIMESTAMPDIFF",
        node: "date_diff",
        shape: CallShape::Difference,
        pair: Some(TIMESTAMPDIFF_PAIR),
    },
    SpellingRule {
        name: "YEAR",
        node: "year",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "QUARTER",
        node: "quarter",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "MONTH",
        node: "month",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "DAY",
        node: "day",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "HOUR",
        node: "hour",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "MINUTE",
        node: "minute",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "SECOND",
        node: "second",
        shape: CallShape::Unary,
        pair: Some(PART_FUNCTIONS_PAIR),
    },
    SpellingRule {
        name: "COUNT",
        node: "count",
        shape: CallShape::Count,
        pair: None,
    },
    SpellingRule {
        name: "SUM",
        node: "sum",
        shape: CallShape::Aggregate,
        pair: None,
    },
    SpellingRule {
        name: AVG_NAME,
        node: "avg",
        shape: CallShape::Aggregate,
        pair: None,
    },
    SpellingRule {
        name: "MIN",
        node: "min",
        shape: CallShape::Aggregate,
        pair: None,
    },
    SpellingRule {
        name: "MAX",
        node: "max",
        shape: CallShape::Aggregate,
        pair: None,
    },
    SpellingRule {
        name: "ROW_NUMBER",
        node: "row_number",
        shape: CallShape::Ranking,
        pair: None,
    },
    SpellingRule {
        name: "RANK",
        node: "rank",
        shape: CallShape::Ranking,
        pair: None,
    },
    SpellingRule {
        name: "DENSE_RANK",
        node: "dense_rank",
        shape: CallShape::Ranking,
        pair: None,
    },
    SpellingRule {
        name: "LAG",
        node: "lag",
        shape: CallShape::Offset,
        pair: None,
    },
    SpellingRule {
        name: "LEAD",
        node: "lead",
        shape: CallShape::Offset,
        pair: None,
    },
    SpellingRule {
        name: "FIRST_VALUE",
        node: "first_value",
        shape: CallShape::FirstLast,
        pair: None,
    },
    SpellingRule {
        name: "LAST_VALUE",
        node: "last_value",
        shape: CallShape::FirstLast,
        pair: None,
    },
];

/// The pair behind converting `TEXT`, `STRING` and `STRING(n)` as `VARCHAR`.
pub const TEXT_TYPE_PAIR: &str = "text_type_to_varchar";
/// The serialised type names written `TEXT` and `STRING`.
pub const TEXT_TYPE_SPELLINGS: &[&str] = &["text", "string"];
/// The pair behind converting `TO_NUMBER` and its other names as a cast to NUMBER.
pub const TO_NUMBER_PAIR: &str = "to_number_to_cast";
/// The pair behind converting `TO_VARCHAR(x)` and `TO_CHAR(x)` as a cast to VARCHAR.
pub const TO_VARCHAR_PAIR: &str = "to_varchar_to_cast";
/// TO_VARCHAR and TO_CHAR of a date or timestamp with a literal format.
pub const TEMPORAL_TEXT_FORMAT: &str = "rule.temporal_text_format";
/// The pair behind converting `TO_DOUBLE` and `TRY_TO_DOUBLE` as a cast to FLOAT.
pub const TO_DOUBLE_PAIR: &str = "to_double_to_cast";
/// The pair behind converting `MOD(a, b)` as `a % b`.
pub const MOD_PAIR: &str = "mod_function_to_operator";
/// The pair behind converting `LEN` as `LENGTH`.
pub const LEN_PAIR: &str = "len_to_length";
/// The pair behind converting `TIMEDIFF` as `DATEDIFF`.
pub const TIMEDIFF_PAIR: &str = "timediff_to_datediff";
/// The pair behind converting `TIMESTAMPDIFF` as `DATEDIFF`.
pub const TIMESTAMPDIFF_PAIR: &str = "timestampdiff_to_datediff";
/// The pair behind converting `YEAR(x)`, `QUARTER(x)` ... `SECOND(x)` as `DATE_PART(unit, x)`.
pub const PART_FUNCTIONS_PAIR: &str = "part_functions_to_date_part";
/// Spellings other engines accept that are not in Snowflake's function reference.
pub const NOT_SNOWFLAKE_FUNCTIONS: &[&str] = &[
    "CHAR_LENGTH",
    "CHARACTER_LENGTH",
    "UCASE",
    "LCASE",
    "IF",
    "IIF",
    "STARTS_WITH",
    "ENDS_WITH",
    "DATE_DIFF",
];
/// The pair behind converting `t RLIKE p` and `RLIKE(t, p)` through the `REGEXP_LIKE` rule.
pub const RLIKE_PAIR: &str = "rlike_to_regexp_like";
/// A computed `v[i]` spelled as GET.
pub const SUBSCRIPT_PAIR: &str = "subscript_to_get";
/// POSITION spelled as CHARINDEX.
pub const POSITION_PAIR: &str = "position_to_charindex";
/// The pair behind converting `DATE '...'`, `TIMESTAMP '...'` and `TIME '...'` as casts of their text.
pub const TYPED_LITERAL_PAIR: &str = "typed_literal_to_cast";
/// The parser's literal types for typed literals, each also the type its text is cast to.
pub(crate) const TYPED_LITERAL_KINDS: &[&str] = &["date", "timestamp", "time"];
/// The pair behind converting OBJECT_AGG of a typed value as OBJECT_AGG of its TO_VARIANT.
pub const OBJECT_AGG_VALUE_PAIR: &str = "object_agg_value_to_variant";

/// Every recorded spelling pair; `sqlbabel verify` requires both spellings' results to match.
pub const SPELLING_PAIRS: &[SpellingPair] = &[
    SpellingPair {
        id: TYPED_LITERAL_PAIR,
        source: "DATE 's', TIMESTAMP 's' and TIME 's'",
        canonical: "CAST('s' AS DATE), CAST('s' AS TIMESTAMP) and CAST('s' AS TIME)",
        cases: "fidelity/typed_literals.toml",
    },
    SpellingPair {
        id: OBJECT_AGG_VALUE_PAIR,
        source: "OBJECT_AGG(k, x) of a NUMBER x",
        canonical: "OBJECT_AGG(k, TO_VARIANT(x))",
        cases: "fidelity/object_agg_values.toml",
    },
    SpellingPair {
        id: "variant_path_to_get_path",
        source: "v:a.b[0]",
        canonical: "GET_PATH(v, 'a.b[0]')",
        cases: "fidelity/variant_path.toml",
    },
    SpellingPair {
        id: TEXT_TYPE_PAIR,
        source: "TEXT, STRING and STRING(n)",
        canonical: "VARCHAR and VARCHAR(n)",
        cases: "fidelity/text_type.toml",
    },
    SpellingPair {
        id: SUBSCRIPT_PAIR,
        source: "v[i] and v[k] with an index or key computed per row",
        canonical: "GET(v, i) and GET(v, k)",
        cases: "fidelity/subscript_get.toml",
    },
    SpellingPair {
        id: POSITION_PAIR,
        source: "POSITION(s, t [, n]) and POSITION(s IN t)",
        canonical: "CHARINDEX(s, t [, n])",
        cases: "fidelity/position.toml",
    },
    SpellingPair {
        id: RLIKE_PAIR,
        source: "t RLIKE p, RLIKE(t, p [, flags])",
        canonical: "REGEXP_LIKE(t, p)",
        cases: "fidelity/rlike.toml",
    },
    SpellingPair {
        id: TO_NUMBER_PAIR,
        source: "TO_NUMBER(s [, p [, s]]), TO_DECIMAL, TO_NUMERIC and their TRY_ forms",
        canonical: "CAST(s AS NUMBER(p, s)) and TRY_CAST(s AS NUMBER(p, s))",
        cases: "fidelity/to_number.toml",
    },
    SpellingPair {
        id: TO_DOUBLE_PAIR,
        source: "TO_DOUBLE(s) and TRY_TO_DOUBLE(s)",
        canonical: "CAST(s AS FLOAT) and TRY_CAST(s AS FLOAT)",
        cases: "fidelity/to_double.toml",
    },
    SpellingPair {
        id: TO_VARCHAR_PAIR,
        source: "TO_VARCHAR(x) and TO_CHAR(x)",
        canonical: "CAST(x AS VARCHAR)",
        cases: "fidelity/to_varchar.toml",
    },
    SpellingPair {
        id: MOD_PAIR,
        source: "MOD(a, b)",
        canonical: "a % b",
        cases: "fidelity/mod.toml",
    },
    SpellingPair {
        id: "from_values_to_subquery",
        source: "FROM VALUES (...) AS v(c)",
        canonical: "FROM (VALUES (...)) AS v(c)",
        cases: "fidelity/from_values.toml",
    },
    SpellingPair {
        id: LEN_PAIR,
        source: "LEN(s)",
        canonical: "LENGTH(s)",
        cases: "fidelity/len.toml",
    },
    SpellingPair {
        id: TIMEDIFF_PAIR,
        source: "TIMEDIFF(unit, a, b)",
        canonical: "DATEDIFF(unit, a, b)",
        cases: "fidelity/timediff.toml",
    },
    SpellingPair {
        id: TIMESTAMPDIFF_PAIR,
        source: "TIMESTAMPDIFF(unit, a, b)",
        canonical: "DATEDIFF(unit, a, b)",
        cases: "fidelity/timestampdiff.toml",
    },
    SpellingPair {
        id: PART_FUNCTIONS_PAIR,
        source: "YEAR(x), QUARTER(x), MONTH(x), DAY(x), HOUR(x), MINUTE(x), SECOND(x), DAYOFWEEKISO(x)",
        canonical: "DATE_PART(unit, x)",
        cases: "fidelity/part_functions.toml",
    },
];

/// Default wall time for converting one statement: far beyond any conversion seen so far.
pub const DEFAULT_BUDGET_MILLISECONDS: u64 = 120_000;
/// Default bound on emitted SQL as a multiple of the source text.
pub const DEFAULT_BUDGET_SIZE_RATIO: u64 = 2_000;
/// Emitted SQL up to this size is within budget whatever the source's size.
pub const DEFAULT_BUDGET_MINIMUM_BYTES: u64 = 4 * 1024 * 1024;

/// The field a located parse records a node's source range in.
pub const SPAN_FIELD: &str = "span";
/// A source range's first character.
pub const SPAN_START: &str = "start";
/// A source range's end, one past its last character.
pub const SPAN_END: &str = "end";

/// Node kinds whose value is a BOOLEAN whatever their operands.
pub const PREDICATE_KINDS: &[&str] = &[
    "eq",
    "neq",
    "lt",
    "lte",
    "gt",
    "gte",
    "null_safe_eq",
    "null_safe_neq",
    "and",
    "or",
    "not",
    "is_null",
    "in",
    "between",
    "exists",
    "like",
    "i_like",
    "regexp_like",
    "starts_with",
    "ends_with",
];

/// Node kinds whose value is a VARCHAR whatever their operands.
pub const TEXT_RESULT_KINDS: &[&str] = &["upper", "lower", "trim", "substring", "concat"];

/// Functions whose documented result type is fixed, for typing them while collecting refusals.
pub const FUNCTION_RESULT_TYPES: &[(&str, SnowflakeType)] = &[
    (
        "TRY_TO_TIMESTAMP_NTZ",
        SnowflakeType::TimestampNtz { precision: 9 },
    ),
    (
        "TO_TIMESTAMP_NTZ",
        SnowflakeType::TimestampNtz { precision: 9 },
    ),
    (
        "TRY_TO_TIMESTAMP_TZ",
        SnowflakeType::TimestampTz { precision: 9 },
    ),
    (
        "TO_TIMESTAMP_TZ",
        SnowflakeType::TimestampTz { precision: 9 },
    ),
    (
        "TRY_TO_TIMESTAMP_LTZ",
        SnowflakeType::TimestampLtz { precision: 9 },
    ),
    (
        "TO_TIMESTAMP_LTZ",
        SnowflakeType::TimestampLtz { precision: 9 },
    ),
    (
        "CURRENT_TIMESTAMP",
        SnowflakeType::TimestampLtz { precision: 9 },
    ),
    ("SYSDATE", SnowflakeType::TimestampNtz { precision: 9 }),
    ("TRY_TO_DATE", SnowflakeType::Date),
    ("TO_DATE", SnowflakeType::Date),
    ("DATE", SnowflakeType::Date),
    ("CURRENT_DATE", SnowflakeType::Date),
    ("TRY_TO_TIME", SnowflakeType::Time { precision: 9 }),
    ("TO_TIME", SnowflakeType::Time { precision: 9 }),
    ("TRY_TO_BOOLEAN", SnowflakeType::Boolean),
    ("TO_BOOLEAN", SnowflakeType::Boolean),
    ("REGEXP_LIKE", SnowflakeType::Boolean),
    ("ARRAY_CONTAINS", SnowflakeType::Boolean),
    ("IS_OBJECT", SnowflakeType::Boolean),
    ("IS_ARRAY", SnowflakeType::Boolean),
    ("TO_VARCHAR", SnowflakeType::Varchar),
    ("TO_CHAR", SnowflakeType::Varchar),
    ("REGEXP_SUBSTR", SnowflakeType::Varchar),
    ("REGEXP_REPLACE", SnowflakeType::Varchar),
    ("INITCAP", SnowflakeType::Varchar),
    ("SOUNDEX", SnowflakeType::Varchar),
    ("HEX_ENCODE", SnowflakeType::Varchar),
    ("TRY_HEX_DECODE_STRING", SnowflakeType::Varchar),
    ("SPLIT_PART", SnowflakeType::Varchar),
    ("REPLACE", SnowflakeType::Varchar),
    ("CHR", SnowflakeType::Varchar),
    ("MD5", SnowflakeType::Varchar),
    ("SHA2", SnowflakeType::Varchar),
    ("ARRAY_TO_STRING", SnowflakeType::Varchar),
    ("LISTAGG", SnowflakeType::Varchar),
    ("TYPEOF", SnowflakeType::Varchar),
    ("PARSE_JSON", SnowflakeType::SemiStructured),
    ("TRY_PARSE_JSON", SnowflakeType::SemiStructured),
    ("OBJECT_CONSTRUCT", SnowflakeType::SemiStructured),
    ("OBJECT_CONSTRUCT_KEEP_NULL", SnowflakeType::SemiStructured),
    ("OBJECT_INSERT", SnowflakeType::SemiStructured),
    ("OBJECT_AGG", SnowflakeType::SemiStructured),
    ("ARRAY_AGG", SnowflakeType::SemiStructured),
    ("ARRAY_CONSTRUCT", SnowflakeType::SemiStructured),
    ("ARRAY_CAT", SnowflakeType::SemiStructured),
    ("FILTER", SnowflakeType::SemiStructured),
    ("GET", SnowflakeType::SemiStructured),
    ("GET_PATH", SnowflakeType::SemiStructured),
    ("TO_VARIANT", SnowflakeType::SemiStructured),
    ("SPLIT", SnowflakeType::SemiStructured),
    (
        "COUNT_IF",
        SnowflakeType::Number {
            precision: 18,
            scale: 0,
        },
    ),
];
/// Node kinds whose shapes are named as calls, `fn:<NAME>`, besides generic calls.
pub(crate) const SHAPE_CALL_KINDS: &[&str] = &["aggregate_function"];
/// Node kinds an argument's source is read through: parentheses and comments.
pub(crate) const SHAPE_WRAPPER_KINDS: &[&str] = &["paren", "annotated"];
/// The shape facet naming a cast's target type family.
pub(crate) const TARGET_FACET: &str = "target";
/// The shape facet naming the scale a FLOAT is cast to.
pub(crate) const FLOAT_SCALE_FACET: &str = "float_scale";
/// The shape facet naming a LIKE's quantifier: `none`, `any` or `all`.
pub(crate) const QUANTIFIER_FACET: &str = "quantifier";
/// A LIKE's quantifier when none is written.
pub(crate) const NO_QUANTIFIER: &str = "none";
/// The shape facet recording a negation written infix, as in `x NOT LIKE p`.
pub(crate) const NEGATED_FACET: &str = "negated";
/// The value of `negated` for an infix negation.
pub(crate) const INFIX_NEGATION: &str = "infix";
/// The shape facet naming a window's function.
pub(crate) const FUNCTION_FACET: &str = "function";
/// The shape facet naming a window's frame: unordered, ordered, whole partition, rows or range.
pub(crate) const FRAME_FACET: &str = "frame";
/// The construct a window's partition and order keys convert under, outside the window's shape.
pub(crate) const WINDOW_KEYS_CONSTRUCT: &str = "node:window_keys";
/// The shape facet naming a window's partition key family: `none`, a family or `several`.
pub(crate) const PARTITION_FACET: &str = "partition";
/// The `partition` facet of a window without PARTITION BY.
pub(crate) const NO_PARTITION: &str = "none";
/// The `partition` facet of a window partitioned by several keys.
pub(crate) const SEVERAL_PARTITION_KEYS: &str = "several";
/// The LIKE wildcards, which a LIKE escape character must precede.
pub(crate) const LIKE_WILDCARDS: [char; 2] = ['%', '_'];
/// The node kind of unary minus.
pub(crate) const NEGATE_KIND: &str = "neg";
/// The node kind of a literal.
pub(crate) const LITERAL_KIND: &str = "literal";
/// The furthest text position SUBSTR, LEFT and RIGHT pass to DuckDB, beyond any Snowflake text.
pub(crate) const TEXT_POSITION_LIMIT: &str = "2147483647";
/// ROUND, whose FLOAT form to positive places overflows as Snowflake computes it.
pub(crate) const ROUND_FUNCTION: &str = "ROUND";
/// The node kind of a function call.
pub(crate) const FUNCTION_KIND: &str = "function";
/// ARRAY_CONSTRUCT, whose undefined elements text and ARRAY_TO_STRING write when it is direct.
pub(crate) const ARRAY_CONSTRUCT_NAME: &str = "ARRAY_CONSTRUCT";
/// Array builders whose ARRAY OBJECT_PICK was recorded picking by its elements.
pub(crate) const PICKED_ARRAY_FUNCTIONS: [&str; 2] = ["ARRAY_CONSTRUCT", "ARRAY_EXCEPT"];
/// Calls whose VARIANT result keeps the leaf kind proven from their arguments.
pub(crate) const LEAF_KIND_CALLS: [&str; 8] = [
    "MAX_BY",
    "MIN_BY",
    "ARRAY_CONSTRUCT",
    "OBJECT_CONSTRUCT",
    "OBJECT_CONSTRUCT_KEEP_NULL",
    "TO_VARIANT",
    "ARRAY_AGG",
    "IFF",
];
/// The array builders ARRAY_SIZE reads through, counting a SQL NULL element as Snowflake does.
pub(crate) const COUNTED_ARRAY_FUNCTIONS: [&str; 4] = [
    "ARRAY_APPEND",
    "ARRAY_PREPEND",
    "ARRAY_CAT",
    "ARRAY_CONSTRUCT",
];
/// Why SYSTEM$TYPEOF text refuses where its storage suffix would be read.
pub(crate) const TYPE_SUFFIX_UNREMOVED: &str = "SYSTEM$TYPEOF text read before \
    REGEXP_REPLACE(..., '\\[.*\\]$', '') removes its storage suffix, which depends on Snowflake's plan";
/// Why a construct that reads VARIANTs only as JSON refuses a VARIANT built from a FLOAT.
pub(crate) const VARIANT_HELD_UNREAD: &str = "a VARIANT built from a FLOAT, which this construct \
                                               reads only as JSON, where the FLOAT's type is lost";

/// The aggregate taking the value at the largest key; MIN_BY takes the smallest.
pub const MAX_BY_FUNCTION: &str = "MAX_BY";
/// Why removing duplicate VARIANTs refuses: DuckDB compares JSON as written, keys in their order.
pub const DUPLICATE_VARIANTS: &str = "removing duplicate VARIANT values, which DuckDB compares by their JSON as written, not as VARIANT equality does";

/// `$n` column positions over the only FROM source.
pub const POSITIONAL_COLUMN: &str = "rule.positional_column";
/// How the parsed tree marks a `$n` parameter.
pub(crate) const DOLLAR_PARAMETER: &str = "Dollar";
/// VALUES rows as a query or FROM source.
pub const VALUES_ROWS: &str = "rule.values_rows";
/// The column names Snowflake gives VALUES rows: COLUMN1, COLUMN2 and so on.
pub(crate) const VALUES_COLUMN_PREFIX: &str = "COLUMN";
/// NTILE, which the parser keeps as a generic call.
pub(crate) const NTILE_NAME: &str = "NTILE";
/// The node kind of a parenthesised list.
pub(crate) const TUPLE_KIND: &str = "tuple";
/// ARRAY_AGG, which converts as a window function over a partition alone.
pub(crate) const ARRAY_AGG_NAME: &str = "ARRAY_AGG";
/// RATIO_TO_REPORT, which the parser keeps as a generic call.
pub(crate) const RATIO_TO_REPORT_NAME: &str = "RATIO_TO_REPORT";
/// IS_INTEGER, which reads TYPEOF's INTEGER where IS_DECIMAL also reads DECIMAL.
pub(crate) const IS_INTEGER_NAME: &str = "IS_INTEGER";
/// The most VALUES rows converted.
pub(crate) const VALUES_ROWS_LIMIT: usize = 1000;
/// DATEDIFF units whose boundaries every whole-minute UTC offset shares, counted on UTC instants.
pub(crate) const OFFSET_FREE_UNITS: [&str; 2] = ["MINUTE", "SECOND"];
/// JOIN ... USING.
pub const JOIN_USING: &str = "rule.join_using";
/// ASOF JOIN ... MATCH_CONDITION.
pub const ASOF_JOIN: &str = "rule.asof_join";
/// How the parsed tree names an ASOF join's kind.
pub(crate) const ASOF_KIND: &str = "AsOf";
/// The relation name given a FROM subquery written without an alias, which no source name can match.
pub(crate) const UNALIASED_SUBQUERY_PREFIX: &str = "__SQLBABEL_SUBQUERY_";
/// Text branches of COALESCE, NVL, IFF and CASE read as the other branches' type.
pub const TEXT_BRANCHES: &str = "rule.text_branches";
/// COALESCE, NVL, IFF and CASE whose branches are all untyped NULLs.
pub const NULL_BRANCHES: &str = "rule.null_branches";
/// The VARCHAR type's name.
pub(crate) const VARCHAR_NAME: &str = "VARCHAR";
/// Set operations reading a branch's VARIANT as text beside another branch's text.
pub const VARIANT_TEXT_BRANCHES: &str = "rule.variant_text_branches";
/// VARIANTs told apart by the text Snowflake writes for them, in DISTINCT and GROUP BY.
pub const VARIANT_EQUALITY_BY_TEXT: &str = "rule.variant_equality_by_text";
/// JAROWINKLER_SIMILARITY.
pub const JARO_WINKLER: &str = "rule.jaro_winkler";
/// FIRST_VALUE and LAST_VALUE over an explicit ROWS frame.
pub const WINDOW_VALUE_FRAME: &str = "rule.window_value_frame";
/// SUBSTR lengths computed from whole NUMBERs, negative ones as zero.
pub const COMPUTED_SUBSTR_LENGTH: &str = "rule.computed_substr_length";
/// DATEADD and TIMESTAMPADD amounts with a fraction, rounded half away from zero.
pub const FRACTIONAL_DATE_AMOUNT: &str = "rule.fractional_date_amount";
/// A DATE plus or minus a whole number of days.
pub const DATE_DAY_ARITHMETIC: &str = "rule.date_day_arithmetic";
/// The unit DATE arithmetic with a number adds.
pub(crate) const DAY_UNIT: &str = "DAY";
/// NULLIFZERO.
pub const NULL_IF_ZERO_RULE: &str = "rule.null_if_zero";
/// LN and EXP of a NUMBER or FLOAT.
pub const LOGARITHM: &str = "rule.logarithm";
/// Elementary functions that compute in double precision.
pub const FLOAT_MATH: &str = "rule.float_math";
/// Scalar metrics over explicitly cast vectors.
pub const VECTOR_METRIC: &str = "rule.vector_metric";
/// Read H3 indexes directly and use signed native H3 for bounded spatial operations.
pub const H3_INDEX: &str = "rule.h3_index";
pub(crate) const H3_CONSTRUCTS: &[&str] = &[
    "fn:H3_CELL_TO_BOUNDARY",
    "fn:H3_CELL_TO_CHILDREN",
    "fn:H3_CELL_TO_CHILDREN_STRING",
    "fn:H3_CELL_TO_PARENT",
    "fn:H3_CELL_TO_POINT",
    "fn:H3_COMPACT_CELLS",
    "fn:H3_COMPACT_CELLS_STRINGS",
    "fn:H3_COVERAGE",
    "fn:H3_COVERAGE_STRINGS",
    "fn:H3_GET_RESOLUTION",
    "fn:H3_GRID_DISK",
    "fn:H3_GRID_DISTANCE",
    "fn:H3_GRID_PATH",
    "fn:H3_INT_TO_STRING",
    "fn:H3_IS_PENTAGON",
    "fn:H3_IS_VALID_CELL",
    "fn:H3_LATLNG_TO_CELL",
    "fn:H3_LATLNG_TO_CELL_STRING",
    "fn:H3_POINT_TO_CELL",
    "fn:H3_POINT_TO_CELL_STRING",
    "fn:H3_POLYGON_TO_CELLS",
    "fn:H3_POLYGON_TO_CELLS_STRINGS",
    "fn:H3_STRING_TO_INT",
    "fn:H3_TRY_COVERAGE",
    "fn:H3_TRY_COVERAGE_STRINGS",
    "fn:H3_TRY_GRID_DISTANCE",
    "fn:H3_TRY_GRID_PATH",
    "fn:H3_TRY_POLYGON_TO_CELLS",
    "fn:H3_TRY_POLYGON_TO_CELLS_STRINGS",
    "fn:H3_UNCOMPACT_CELLS",
    "fn:H3_UNCOMPACT_CELLS_STRINGS",
];
/// Scalar readers of constructed geometries and geographies.
pub const GEOMETRY_READER: &str = "rule.geometry_reader";
pub(crate) const GEOMETRY_CONSTRUCTS: &[&str] = &[
    "fn:ST_NPOINTS",
    "fn:ST_DIMENSION",
    "fn:ST_INTERPOLATE",
    "fn:ST_SIMPLIFY",
    "fn:ST_MAKELINE",
    "fn:ST_COLLECT",
    "fn:ST_MAKEPOINT",
    "fn:TO_GEOGRAPHY",
    "fn:TRY_TO_GEOGRAPHY",
    "fn:ST_GEOGRAPHYFROMWKT",
    "fn:ST_GEOGRAPHYFROMEWKT",
    "fn:ST_GEOGRAPHYFROMTEXT",
    "fn:ST_GEOGFROMWKT",
    "fn:ST_GEOGFROMEWKT",
    "fn:ST_GEOGFROMTEXT",
    "fn:ST_GEOGRAPHYFROMWKB",
    "fn:ST_GEOGRAPHYFROMEWKB",
    "fn:ST_GEOGFROMWKB",
    "fn:ST_GEOGFROMEWKB",
    "fn:ST_STARTPOINT",
    "fn:ST_ENDPOINT",
    "fn:ST_POINTN",
    "fn:ST_ASWKT",
    "fn:ST_ASGEOJSON",
    "fn:ST_GEOHASH",
    "fn:ST_GEOGFROMGEOHASH",
    "fn:ST_GEOGPOINTFROMGEOHASH",
    "fn:ST_GEOMPOINTFROMGEOHASH",
    "fn:ST_GEOMFROMGEOHASH",
    "fn:ST_MAKEPOLYGON",
    "fn:ST_MAKEPOLYGONORIENTED",
    "fn:ST_BUFFER",
    "fn:ST_CENTROID",
    "fn:ST_ENVELOPE",
    "fn:ST_TRANSFORM",
    "fn:ST_UNION",
    "fn:ST_UNION_AGG",
    "fn:ST_INTERSECTION_AGG",
    "fn:ST_DIFFERENCE",
    "fn:ST_SYMDIFFERENCE",
    "fn:ST_INTERSECTION",
    "fn:ST_ISVALID",
    "fn:TO_GEOMETRY",
    "fn:TRY_TO_GEOMETRY",
    "fn:ST_MAKEGEOMPOINT",
    "fn:ST_SETSRID",
    "fn:ST_ASTEXT",
    "fn:ST_ASEWKT",
    "fn:ST_ASWKB",
    "fn:ST_ASBINARY",
    "fn:ST_ASEWKB",
    "fn:ST_X",
    "fn:ST_Y",
    "fn:ST_XMIN",
    "fn:ST_XMAX",
    "fn:ST_YMIN",
    "fn:ST_YMAX",
    "fn:ST_AREA",
    "fn:ST_LENGTH",
    "fn:ST_PERIMETER",
    "fn:ST_CONTAINS",
    "fn:ST_WITHIN",
    "fn:ST_COVERS",
    "fn:ST_COVEREDBY",
    "fn:ST_DISJOINT",
    "fn:ST_INTERSECTS",
    "fn:ST_DISTANCE",
    "fn:ST_HAUSDORFFDISTANCE",
    "fn:ST_DWITHIN",
    "fn:ST_AZIMUTH",
    "fn:ST_SRID",
    "fn:ST_GEOMETRYFROMWKT",
    "fn:ST_GEOMETRYFROMEWKT",
    "fn:ST_GEOMETRYFROMTEXT",
    "fn:ST_GEOMFROMWKT",
    "fn:ST_GEOMFROMEWKT",
    "fn:ST_GEOMFROMTEXT",
    "fn:ST_GEOMETRYFROMWKB",
    "fn:ST_GEOMETRYFROMEWKB",
    "fn:ST_GEOMFROMWKB",
    "fn:ST_GEOMFROMEWKB",
];
/// Read an address as text or test for NULL.
pub const IP_TEXT: &str = "rule.ip_text";
pub(crate) const VECTOR_DIMENSION_LIMIT: u64 = 4096;
/// Numeric exponentiation.
pub const POWER_RULE: &str = "rule.power";
/// The natural logarithm's name, beside EXP.
pub(crate) const LN_NAME: &str = "LN";
/// ARRAY_SORT of one array.
pub const ARRAY_SORT_RULE: &str = "rule.array_sort";
/// ARRAY_FLATTEN.
pub const ARRAY_FLATTEN_RULE: &str = "rule.array_flatten";
/// TO_ARRAY.
pub const TO_ARRAY_RULE: &str = "rule.to_array";
/// AS functions that keep values of the requested kind without coercing strings.
pub const AS_VARIANT_RULE: &str = "rule.as_variant";
/// Type-specific VARIANT readers.
pub(crate) const AS_VARIANT_CONSTRUCTS: &[&str] = &[
    "fn:AS_ARRAY",
    "fn:AS_OBJECT",
    "fn:AS_BOOLEAN",
    "fn:AS_CHAR",
    "fn:AS_VARCHAR",
    "fn:AS_DOUBLE",
    "fn:AS_REAL",
    "fn:AS_INTEGER",
    "fn:AS_NUMBER",
    "fn:AS_DECIMAL",
    "fn:AS_DATE",
    "fn:AS_TIME",
    "fn:AS_TIMESTAMP_NTZ",
    "fn:AS_TIMESTAMP_LTZ",
    "fn:AS_TIMESTAMP_TZ",
    "fn:AS_BINARY",
];
/// ARRAY_REMOVE_AT.
pub const ARRAY_REMOVE_AT_RULE: &str = "rule.array_remove_at";
/// ARRAYS_ZIP.
pub const ARRAYS_ZIP_RULE: &str = "rule.arrays_zip";
/// ARRAYS_TO_OBJECT.
pub const ARRAY_PAIR_RULE: &str = "rule.arrays_to_object";
pub const ARRAY_PAIR_SPEC: crate::snowflake::conversion::models::RuleSpec =
    crate::snowflake::conversion::models::RuleSpec {
        id: ARRAY_PAIR_RULE,
        constructs: &["fn:ARRAYS_TO_OBJECT"],
        conditions: "Equally long arrays of unique string keys and JSON values. Skip missing keys, retain missing values as JSON null. Unequal lengths and non-string keys raise.",
        failures: sqlbabel_diagnostics::failures::constants::ARRAY_PAIR_FAILURES,
    };
/// ARRAY_REVERSE.
pub const ARRAY_REVERSE_RULE: &str = "rule.array_reverse";
/// ARRAY_MAX and ARRAY_MIN.
pub const ARRAY_EXTREME_RULE: &str = "rule.array_extreme";
/// ARRAY_MAX's name, beside ARRAY_MIN.
pub(crate) const ARRAY_MAX_NAME: &str = "ARRAY_MAX";
/// ARRAY_INTERSECTION, ARRAYS_OVERLAP and ARRAY_DISTINCT.
pub const ARRAY_SET_RULE: &str = "rule.array_set";
/// ARRAY_APPEND.
pub const ARRAY_APPEND_RULE: &str = "rule.array_append";
/// ARRAY_SLICE.
pub const ARRAY_SLICE_RULE: &str = "rule.array_slice";
/// ARRAY_GENERATE_RANGE.
pub const ARRAY_RANGE_RULE: &str = "rule.array_range";
/// ARRAY_SORT, which sorts ARRAY_AGG's values in the aggregate and other arrays as values.
pub(crate) const SORTED_ARRAY_FUNCTION: &str = "ARRAY_SORT";
/// REGEXP_COUNT and REGEXP_INSTR.
pub const REGEXP_COUNTING: &str = "rule.regexp_counting";
/// The recorded type of REGEXP_COUNT and REGEXP_INSTR.
pub const REGEXP_COUNT_TYPE: SnowflakeType = SnowflakeType::Number {
    precision: 18,
    scale: 0,
};
/// SHA2 of text.
pub const TEXT_SHA2: &str = "rule.text_sha2";
/// SHA2's default digest size, the one DuckDB computes.
pub(crate) const SHA2_DEFAULT_BITS: u64 = 256;
/// The function decoding hexadecimal text to NULL rather than failing.
pub(crate) const TRYING_HEX_DECODE: &str = "TRY_HEX_DECODE_STRING";
/// Snowflake's message for HEX_DECODE_STRING of text that is not hexadecimal UTF-8.
pub(crate) const HEX_DECODE_MESSAGE: &str = "The following string is not a legal hex-encoded value";
/// DAYNAME and MONTHNAME.
pub const DAY_NAME_RULE: &str = "rule.day_name";
/// NEXT_DAY and PREVIOUS_DAY.
pub const WEEKDAY_RULE: &str = "rule.weekday";
/// Half-open periods consumed by a predicate or endpoint selector.
pub const PERIOD_RULE: &str = "rule.period";
pub(crate) const PERIOD_CONSTRUCT: &str = "PERIOD_CONSTRUCT";
pub(crate) const PERIOD_BEGIN: &str = "PERIOD_BEGIN";
pub(crate) const PERIOD_CONTAINS: &str = "PERIOD_CONTAINS";
/// LAST_DAY of a DATE or TIMESTAMP_NTZ in its calendar period.
pub const LAST_DAY_RULE: &str = "rule.last_day";
/// SQRT's name, beside LN and EXP.
pub(crate) const SQRT_NAME: &str = "SQRT";
/// TRY_TO_DOUBLE of a FLOAT, the value itself.
pub const FLOAT_TO_DOUBLE: &str = "rule.float_to_double";
/// REGEXP_REPLACE and REGEXP_SUBSTR with a pattern from a column.
pub const REGEXP_COLUMN_PATTERN: &str = "rule.regexp_column_pattern";
/// MAX of JSON-held VARIANTs.
pub const VARIANT_MAX: &str = "rule.variant_max";
/// The parser's node kind for MAX.
pub const MAX_KIND: &str = "max";
/// The OBJECT type name in a cast.
pub const OBJECT_TYPE_NAME: &str = "OBJECT";
/// DIV0 and DIV0NULL.
pub const DIV0_RULE: &str = "rule.div0";
/// MEDIAN.
pub const MEDIAN_RULE: &str = "rule.median";
/// MEDIAN of NUMBER(p,s) is NUMBER(p+3,s+3), its precision capped at 38, as recorded.
pub const MEDIAN_EXTRA_DIGITS: u8 = 3;
/// Significant digits at the result scale up to which a double average rounds back exactly.
pub const MEDIAN_EXACT_DIGITS: u8 = 15;
/// The alias prefix of the relation holding a FULL JOIN USING's merged keys.
pub const USING_ALIAS_PREFIX: &str = "__SQLBABEL_USING_";
/// DuckDB's FULL JOIN keyword.
pub const FULL_JOIN_KEYWORD: &str = "FULL JOIN";
/// The parser's literal kind for a dollar-quoted string, whose text it keeps as written.
pub const DOLLAR_STRING_KIND: &str = "dollar_string";
/// A NUMBER or FLOAT plus or minus an untyped NULL.
pub const NULL_ARITHMETIC: &str = "rule.null_arithmetic";
/// The precision an untyped NULL widens a sum to, as recorded.
pub const NULL_SUM_PRECISION: u8 = 18;
/// IFF, which passes either branch up as it is.
pub const IFF_NAME: &str = "IFF";
/// Text every converted window function holds, which a window cannot hold inside its partition.
pub const WINDOW_MARKER: &str = " OVER (";
/// FLATTEN columns that depend on the input array's order: its positions and the array itself.
pub const FLATTEN_ORDERED_COLUMNS: &[&str] = &["PATH", "INDEX", "THIS"];
/// Calls to a function a user override replaces.
pub const USER_OVERRIDE_RULE: &str = "rule.user_override";
/// The prefix of the macro converted SQL calls a user override by.
pub const OVERRIDE_MACRO_PREFIX: &str = "__sqlbabel_override__";
/// The keyword of an inner join, whose USING keys all take the earlier side's type, as recorded.
pub(crate) const INNER_JOIN_KEYWORD: &str = "JOIN";
/// The sequence-number column of FLATTEN and SPLIT_TO_TABLE, which no rule converts.
pub(crate) const SEQUENCE_COLUMN: &str = "SEQ";
/// Columns FLATTEN and SPLIT_TO_TABLE both bring into scope, which mark a source as one of them.
pub(crate) const SEQUENCE_PEERS: [&str; 2] = ["INDEX", "VALUE"];
/// Offsets that leave a zoned value's wall time at UTC's.
pub(crate) const ZERO_OFFSETS: &[&str] = &["+00:00", "-00:00"];
/// The suffix of the TIMESTAMP_LTZ conversion functions' names.
pub(crate) const LOCAL_ZONE_SUFFIX: &str = "_LTZ";
/// The prefix of the conversion functions that give NULL where their strict forms raise.
pub(crate) const TRY_PREFIX: &str = "TRY_";
/// Why a FROM subquery reading an enclosing query's column is refused.
pub(crate) const CORRELATED_DERIVED: &str =
    "a FROM subquery reading a column of an enclosing query, which no rule converts";
/// How a name several FROM relations hold is refused.
pub(crate) const AMBIGUOUS_SUFFIX: &str = "is ambiguous";
/// A JSON-held VARIANT as a sort key, in ARRAY_SORT's recorded order of kinds.
pub const VARIANT_ORDER_KEY: &str = "rule.variant_order_key";

/// The select item kinds whose Snowflake name keeps quotes or a path: literals and paths into semi-structured values.
pub(crate) const UNALIASED_QUOTED_KINDS: &[&str] = &["j_s_o_n_extract", "literal", "subscript"];
/// The most digits of a whole NUMBER put into a VARIANT unchecked, as JSON reads it as one integer.
pub const WHOLE_JSON_DIGITS: u8 = 18;
pub(crate) const NAMED_AGGREGATES_CONSTRUCTS: &[&str] = &[
    "fn:ACCUMULATE",
    "fn:HLL",
    "fn:APPROX_COUNT_DISTINCT",
    "fn:HLL_ESTIMATE",
    "fn:ANY_VALUE",
    "fn:ARRAY_UNIQUE_AGG",
    "fn:ARRAY_UNION_AGG",
    "fn:COUNT_IF",
    "fn:BOOLOR_AGG",
    "fn:BOOLAND_AGG",
    "fn:BOOLXOR_AGG",
    "fn:BITAND_AGG",
    "fn:BITOR_AGG",
    "fn:BITXOR_AGG",
    "fn:OBJECT_AGG",
];
pub(crate) const DIGEST_CONSTRUCTS: &[&str] = &[
    "fn:APPROX_PERCENTILE",
    "fn:APPROX_PERCENTILE_ACCUMULATE",
    "fn:APPROX_PERCENTILE_COMBINE",
    "fn:APPROX_PERCENTILE_ESTIMATE",
];
pub(crate) const TOP_K_CONSTRUCTS: &[&str] = &[
    "fn:APPROX_TOP_K",
    "fn:APPROX_TOP_K_ACCUMULATE",
    "fn:APPROX_TOP_K_COMBINE",
    "fn:APPROX_TOP_K_ESTIMATE",
];
/// A TIMESTAMP_NTZ compared with a TIMESTAMP_LTZ or TIMESTAMP_TZ in the UTC session.
pub const NAIVE_LOCAL_COMPARISON: &str = "rule.naive_local_comparison";
/// Integer and binary bit operations.
pub const BITWISE_CONSTRUCTS: &[&str] = &[
    "fn:BITAND",
    "fn:BITOR",
    "fn:BITXOR",
    "fn:BITNOT",
    "fn:GETBIT",
    "fn:BITSHIFTLEFT",
    "fn:BITSHIFTRIGHT",
    "fn:BITMAP_BIT_POSITION",
    "fn:BITMAP_BUCKET_NUMBER",
    "fn:BITMAP_ABSOLUTE_POSITION",
];
pub(crate) const FLOAT_MATH_CONSTRUCTS: &[&str] = &[
    "fn:PI",
    "fn:HAVERSINE",
    "fn:ACOS",
    "fn:ACOSH",
    "fn:ASIN",
    "fn:ASINH",
    "fn:ATAN",
    "fn:ATANH",
    "fn:ATAN2",
    "fn:COS",
    "fn:COSH",
    "fn:COT",
    "fn:SIN",
    "fn:SINH",
    "fn:TAN",
    "fn:TANH",
    "fn:DEGREES",
    "fn:RADIANS",
    "fn:CBRT",
    "fn:SQUARE",
    "fn:LOG",
];
pub(crate) const NTH_VALUE_KIND: &str = "nth_value";
pub(crate) const VECTOR_CAST: &str = "VECTOR";
pub(crate) const VECTOR_INTEGER: &str = "INTEGER";
pub(crate) const CHECK_JSON_NAME: &str = "CHECK_JSON";
pub(crate) const GET_NAME: &str = "GET";
pub(crate) const JSON_PATH_TEXT_NAME: &str = "JSON_EXTRACT_PATH_TEXT";
pub(crate) const OBJECT_AGG_NAME: &str = "OBJECT_AGG";
