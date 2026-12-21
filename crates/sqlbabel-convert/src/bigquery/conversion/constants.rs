//! The rules of BigQuery conversion: their names, the errors they raise and the limits they keep.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 128;
/// BigQuery stops recursive CTEs at 500 iterations, including the iteration producing no rows.
pub const RECURSION_LIMIT: u64 = 500;
/// The rule writing the input fixture: a `UNION ALL` of one-row `SELECT`s of typed constants.
pub const FIXTURE_RULE: &str = "bigquery.fixture";
/// The rule writing a query block over the fixture: its select list, `WHERE` and `ORDER BY`.
pub const QUERY_RULE: &str = "bigquery.query";
/// The field a pipe's query block carries when its ORDER BY came before its select items, so a select item may not shadow a column.
pub const PIPE_ORDERED: &str = "pipe_ordered";
/// The rule ordering FLOAT64 keys as BigQuery does: NaN after NULL and before every number.
pub const NAN_ORDER_RULE: &str = "bigquery.nan_order";
/// The rule writing an aggregate call.
pub const AGGREGATE_RULE: &str = "bigquery.aggregate";
/// The rule writing an ARRAY literal, subscript, function or result column.
pub const ARRAY_RULE: &str = "bigquery.array";
/// The messages of the guards raising BigQuery's errors for an array position before the first element and after the last.
pub const ARRAY_INDEX_UNDERFLOW_ERROR: &str =
    "argument rejected: Array index is out of bounds (underflow)";
pub const ARRAY_INDEX_OVERFLOW_ERROR: &str =
    "argument rejected: Array index is out of bounds (overflow)";
/// The messages of the guards raising BigQuery's errors for ARRAY_FIRST and ARRAY_LAST of an empty array.
pub const ARRAY_EMPTY_ERRORS: [&str; 2] = [
    "argument rejected: ARRAY_FIRST cannot get the first element of an empty array",
    "argument rejected: ARRAY_LAST cannot get the last element of an empty array",
];
/// The message of the guard raising BigQuery's error for GENERATE_ARRAY's step of 0.
pub const GENERATE_ARRAY_STEP_ERROR: &str = "argument rejected: GENERATE_ARRAY step cannot be 0";
/// The message of the guard raising BigQuery's error for a NaN bound or step of GENERATE_ARRAY.
pub const GENERATE_ARRAY_NAN_ERROR: &str =
    "argument rejected: GENERATE_ARRAY start, end, and step cannot be NaN";
/// The message of the guard raising BigQuery's error for an infinite step of GENERATE_ARRAY.
pub const GENERATE_ARRAY_INFINITE_ERROR: &str =
    "argument rejected: GENERATE_ARRAY step cannot be +/-inf";
/// The most elements a FLOAT64 GENERATE_ARRAY converts; BigQuery accepts some arrays beyond it and rejects others by a limit it does not publish.
pub const FLOAT_SERIES_LIMIT: u32 = 100_000;
/// Raised where a FLOAT64 GENERATE_ARRAY would pass that limit.
pub const FLOAT_SERIES_ERROR: &str = "statement unsupported: a FLOAT64 GENERATE_ARRAY of more than 100000 elements, beyond which BigQuery's limit is not known";
/// The messages of the guards raising BigQuery's errors for RANGE_BUCKET's array.
pub const RANGE_BUCKET_NULL_ERROR: &str =
    "argument rejected: Elements in input array to RANGE_BUCKET cannot be null";
pub const RANGE_BUCKET_NAN_ERROR: &str =
    "argument rejected: Elements in input array to RANGE_BUCKET cannot be NaN";
pub const RANGE_BUCKET_ORDER_ERROR: &str =
    "argument rejected: Elements in input array to RANGE_BUCKET must be in ascending order";
/// The messages of the guards raising BigQuery's errors for a code point CODE_POINTS_TO_STRING or CODE_POINTS_TO_BYTES cannot write.
pub const CODE_POINT_ERROR: &str = "argument rejected: Invalid codepoint";
pub const ASCII_VALUE_ERROR: &str = "argument rejected: Invalid ASCII value";
/// The message of the guard raising BigQuery's error for a result array holding a NULL.
pub const ARRAY_NULL_ELEMENT_ERROR: &str = "argument rejected: Array cannot have a null element";
/// The rule writing a join of named relations.
pub const JOIN_RULE: &str = "bigquery.join";
/// The rule writing a scalar, EXISTS, IN or ARRAY subquery.
pub const SUBQUERY_RULE: &str = "bigquery.subquery";
/// The message of the guard raising BigQuery's error for a scalar subquery of more than one row.
pub const SCALAR_SUBQUERY_ERROR: &str =
    "argument rejected: Scalar subquery produced more than one element";
/// The rule writing a numbering or navigation call over a window.
pub const WINDOW_RULE: &str = "bigquery.window";
/// The parts of a window specification, which a window naming another may add to it.
pub const WINDOW_PARTS: [&str; 3] = ["partition_by", "order_by", "frame"];
/// BigQuery's approximate aggregates, whose results are estimates from sketches BigQuery does not publish.
pub const APPROXIMATE_AGGREGATES: [&str; 4] = [
    "APPROX_COUNT_DISTINCT",
    APPROX_QUANTILES_NAME,
    "APPROX_TOP_COUNT",
    "APPROX_TOP_SUM",
];
/// Why an approximate aggregate is refused: no DuckDB aggregate returns BigQuery's estimate.
pub const ESTIMATE_REFUSAL: &str = "BigQuery returns an estimate from a sketch whose hash and size it does not publish, which no DuckDB aggregate reproduces: APPROX_COUNT_DISTINCT of 5000 distinct values is 5004";
/// BigQuery's aggregate functions, which `GROUP BY ALL` leaves out of its keys.
pub const AGGREGATE_FUNCTIONS: &[&str] = &[
    "ANY_VALUE",
    "APPROX_COUNT_DISTINCT",
    APPROX_QUANTILES_NAME,
    "APPROX_TOP_COUNT",
    "APPROX_TOP_SUM",
    "ARRAY_AGG",
    "ARRAY_CONCAT_AGG",
    "AVG",
    "BIT_AND",
    "BIT_OR",
    "BIT_XOR",
    "CORR",
    "COUNT",
    "COUNTIF",
    "COVAR_POP",
    "COVAR_SAMP",
    "GROUPING",
    "LOGICAL_AND",
    "LOGICAL_OR",
    "MAX",
    "MAX_BY",
    "MIN",
    "MIN_BY",
    "STDDEV",
    "STDDEV_POP",
    "STDDEV_SAMP",
    "STRING_AGG",
    "SUM",
    "VAR_POP",
    "VAR_SAMP",
    "VARIANCE",
];
/// The `GROUP BY` constructs whose arguments are keys or sets of keys, as the parser names them.
pub const GROUPING_CONSTRUCTS: &[&str] = &["ROLLUP", "CUBE", "GROUPING SETS"];
/// The rule writing a literal.
pub const LITERAL_RULE: &str = "bigquery.literal";
/// The rule writing `CAST` and `SAFE_CAST`.
pub const CAST_RULE: &str = "bigquery.cast";
/// The rule writing `+`, `-`, `*`, `/` and unary minus, raising where BigQuery raises.
pub const ARITHMETIC_RULE: &str = "bigquery.arithmetic";
/// The rule writing the bitwise operators and shifts.
pub const BITWISE_RULE: &str = "bigquery.bitwise";
/// The rule writing comparisons, `IN`, `BETWEEN` and the `IS` tests.
pub const COMPARISON_RULE: &str = "bigquery.comparison";
/// The rule writing `AND`, `OR` and `NOT`.
pub const LOGIC_RULE: &str = "bigquery.logic";
/// The rule writing `CASE`, `IF`, `COALESCE`, `IFNULL` and `NULLIF`.
pub const CONDITIONAL_RULE: &str = "bigquery.conditional";
/// The rule writing a mathematical function call.
pub const MATH_RULE: &str = "bigquery.math";
/// The rule writing a `SAFE.` call or a `SAFE_` function, NULL where the plain call raises.
pub const SAFE_RULE: &str = "bigquery.safe";
/// The node kind of a function call.
pub const FUNCTION_KIND: &str = "function";
/// The name of the fixture's ordering column.
pub const ORDINAL_NAME: &str = "ordinal";
/// The qualifier of a call returning NULL instead of raising.
pub const SAFE_QUALIFIER: &str = "SAFE";
/// The qualifier of the functions over IP addresses and URLs.
pub const NET_QUALIFIER: &str = "NET";
/// BigQuery ML preprocessing functions, without a model.
pub const ML_QUALIFIER: &str = "ML";
/// The encoder returning one integer rather than a sparse vector.
pub const LABEL_ENCODER: &str = "LABEL_ENCODER";
/// The encoder counting each distinct token once per row.
pub const MULTI_HOT_ENCODER: &str = "MULTI_HOT_ENCODER";
/// The encoder returning counts in vocabulary order.
pub const ML_BAG_OF_WORDS: &str = "BAG_OF_WORDS";
/// Largest literal input checked against BigQuery's discrete quartiles.
pub const SMALL_QUANTILE_ROWS: usize = 64;
/// The prefix of the functions that return NULL instead of raising.
pub const SAFE_PREFIX: &str = "SAFE_";
/// The syntax key of a refused CAST of a number to STRING with a FORMAT clause.
pub const NUMBER_FORMAT_SYNTAX: &str = "cast_number_format";
/// The syntax key of any other refused CAST with a FORMAT clause.
pub const CAST_FORMAT_SYNTAX: &str = "cast_format";
/// The divergence a CAST of text with a FORMAT clause relies on: BigQuery's parser reads text outside the strict shape the converted SQL reads, where it raises.
pub const CAST_FORMAT_LENIENT_DIVERGENCE: &str = "cast_format_lenient";
/// The construct the `cast_format_lenient` divergence names.
pub const CAST_FORMAT_CONSTRUCT: &str = "syntax:cast_format";
/// The message of a guard raising BigQuery's FLOAT64 overflow, which DuckDB's kinds read as an overflow.
pub const FLOAT_OVERFLOW_ERROR: &str = "Overflow: double overflow";
/// The messages of guards raising BigQuery's errors of EUCLIDEAN_DISTANCE and COSINE_DISTANCE.
pub const DISTANCE_LENGTH_ERROR: &str = "argument rejected: Array inputs are not equal in length";
pub const DISTANCE_NULL_ERROR: &str = "argument rejected: Unexpected NULL element in input array";
pub const DISTANCE_EMPTY_ERROR: &str =
    "argument rejected: Cannot compute cosine distance against empty array";
pub const DISTANCE_ZERO_ERROR: &str =
    "argument rejected: Cannot compute cosine distance against zero vector";
/// The message of a guard raising BigQuery's INT64 overflow.
pub const INTEGER_OVERFLOW_ERROR: &str = "Overflow: int64 overflow";
/// The message of a guard raising BigQuery's NUMERIC overflow.
pub const NUMERIC_OVERFLOW_ERROR: &str = "Overflow: numeric overflow";
/// The message of a guard raising BigQuery's division by zero.
pub const DIVISION_BY_ZERO_ERROR: &str = "Division by zero";
/// The message of a guard raising for an argument outside a function's domain.
pub const DOMAIN_ERROR: &str = "argument rejected: floating point error in function";
/// The message of a guard raising for a negative shift count.
pub const SHIFT_ERROR: &str = "argument rejected: bitwise shift by negative offset";
/// The message of a guard raising for a bitwise operator over BYTES of unequal lengths.
pub const BITWISE_LENGTH_ERROR: &str =
    "argument rejected: Bitwise binary operator for BYTES requires equal length of the inputs";
/// The message of a guard raising for the square root of a negative number.
pub const SQRT_ERROR: &str = "argument rejected: argument to SQRT cannot be negative";
/// Decimal text BigQuery reads as a NUMERIC: a sign, digits with an optional point, an optional exponent, spaces around it.
pub const NUMERIC_PATTERN: &str =
    "[ \\t\\n\\r\\v\\f]*[+-]?([0-9]+[.]?[0-9]*|[.][0-9]+)([eE][+-]?[0-9]+)?[ \\t\\n\\r\\v\\f]*";
/// Text BigQuery reads as a FLOAT64: a decimal number, or `inf`, `infinity` or `nan` in any case, signed, spaces around it.
pub const FLOAT_PATTERN: &str = "(?i)[ \\t\\n\\r\\v\\f]*[+-]?([0-9]+[.]?[0-9]*([e][+-]?[0-9]+)?|[.][0-9]+([e][+-]?[0-9]+)?|inf|infinity|nan)[ \\t\\n\\r\\v\\f]*";
/// The message of a guard raising for text that is no INT64, FLOAT64 or NUMERIC.
pub const NUMBER_TEXT_ERROR: &str = "text rejected as a number";
/// Text BigQuery reads as a DATE: a four-digit year, then a month and a day of one or two digits.
pub const DATE_TEXT_PATTERN: &str = "[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}";
/// Text BigQuery reads as a TIME: hour, minute and second of one or two digits, a second of 60, and up to 6 fraction digits.
pub const TIME_TEXT_PATTERN: &str =
    "([01]?[0-9]|2[0-3]):[0-5]?[0-9]:(60|[0-5]?[0-9])([.][0-9]{1,6})?";
/// What BigQuery reads between a DATETIME's date and time.
pub const DATETIME_SEPARATOR: &str = "[ Tt]";
/// A second of 60 with its fraction, which BigQuery reads as the next minute, and the minute's last microsecond it is read as before one is added.
pub const LEAP_SECOND_PATTERN: &str = ":60([.][0-9]*)?$";
pub const LAST_MICROSECOND: &str = ":59.999999";
/// The messages of guards raising for text that is no DATE, DATETIME or TIME, worded as DuckDB's classifier reads their kinds.
pub const DATE_TEXT_ERROR: &str = "invalid date field format: BigQuery reads no DATE in the text";
pub const DATETIME_TEXT_ERROR: &str =
    "invalid timestamp field format: BigQuery reads no DATETIME in the text";
pub const TIMESTAMP_TEXT_ERROR: &str =
    "invalid timestamp field format: BigQuery reads no TIMESTAMP in the text";
pub const ZONE_TEXT_ERROR: &str = "argument rejected: Invalid time zone in the text";
/// The divergence a converted statement relies on where it reads a region's rules, such as America/Havana's, from DuckDB's tz database release, which can differ from BigQuery's with no error.
pub const ZONE_RULES_DIVERGENCE: &str = "zone_rules";
/// A zone name as a TIMESTAMP's text may end with one, which BigQuery reads only when it knows the name.
pub const ZONE_NAME_PATTERN: &str = "[A-Za-z][A-Za-z0-9_/+-]*";
pub const TIME_TEXT_ERROR: &str = "invalid time text: BigQuery reads no TIME in it to cast to TIME";
/// The message of a guard raising for text that is no BOOL.
pub const BOOLEAN_TEXT_ERROR: &str = "Bad bool value: cannot cast to BOOL";
/// The message of a guard raising for a non-finite FLOAT64 cast to INT64 or NUMERIC.
pub const NONFINITE_ERROR: &str =
    "argument rejected: illegal conversion of non-finite floating point number";
/// The message of a guard raising for BYTES that are not UTF-8, cast to STRING.
pub const UTF8_ERROR: &str = "argument rejected: invalid cast of bytes to UTF8 string";
/// The characters BigQuery skips around a number it reads from text, as a regular expression class.
pub const SPACE_CLASS: &str = "[ \\t\\n\\r\\v\\f]";
/// The largest NUMERIC, 29 nines, a point and 9 nines.
pub const NUMERIC_MAX: &str = "99999999999999999999999999999.999999999";
/// The digits a NUMERIC keeps after the point.
pub const NUMERIC_SCALE: usize = 9;
/// The digits a NUMERIC keeps before the point.
pub const NUMERIC_WHOLE_DIGITS: usize = 29;
/// The largest shift count that leaves a bit: shifts of 64 or more give 0.
pub const SHIFT_WIDTH: i64 = 64;
/// Zero as a FLOAT64.
pub const DOUBLE_ZERO: f64 = 0.0;
/// One as a FLOAT64.
pub const DOUBLE_ONE: f64 = 1.0;
/// The exponent below which C's `%g` writes a number in scientific notation.
pub const GENERAL_SCIENTIFIC_BELOW: i64 = -4;
/// The node kind of `SAFE_CAST`.
pub const TRY_CAST_KIND: &str = "try_cast";
/// The node kind of `*`.
pub const MULTIPLY_KIND: &str = "mul";
/// The node kind of `<<`.
pub const LEFT_SHIFT_KIND: &str = "bitwise_left_shift";
/// The name of `IFNULL`, which takes exactly two arguments.
pub const IFNULL_NAME: &str = "IFNULL";
/// The arguments `IFNULL` takes.
pub const IFNULL_ARITY: usize = 2;
/// The name of `MOD`.
pub const MOD_NAME: &str = "MOD";
/// The name of `LEAST`.
pub const LEAST_NAME: &str = "LEAST";
/// The fewest items of a `WITH(...)` expression: the `WITH` keyword and its result.
pub const WITH_EXPRESSION_ITEMS: usize = 2;
/// The most arguments `ROUND` and `TRUNC` take after the number: the digit count and the rounding mode.
pub const ROUND_EXTRA_ARGUMENTS: usize = 2;
/// The rule writing a string or bytes function and `||`.
pub const STRING_RULE: &str = "bigquery.string";
/// The string and bytes functions the string rule writes, refused by name for other argument types.
pub const STRING_FUNCTIONS: &[&str] = &[
    "LENGTH",
    "SOUNDEX",
    "SPLIT",
    TEXT_ANALYZE,
    "CHAR_LENGTH",
    "CHARACTER_LENGTH",
    "BYTE_LENGTH",
    "OCTET_LENGTH",
    "UPPER",
    "LOWER",
    "REVERSE",
    "STARTS_WITH",
    "ENDS_WITH",
    "STRPOS",
    "CONCAT",
    "LEFT",
    "RIGHT",
    "REPEAT",
    "LPAD",
    "RPAD",
    "SUBSTR",
    "SUBSTRING",
    "TRIM",
    "LTRIM",
    "RTRIM",
    "REPLACE",
    "TO_HEX",
    "FROM_HEX",
    "TO_BASE64",
    "FROM_BASE64",
    "MD5",
    "SHA1",
    "SHA256",
    "UNICODE",
    "ASCII",
    "CHR",
    "INSTR",
    "REGEXP_CONTAINS",
    "REGEXP_REPLACE",
    "TYPEOF",
    "TRANSLATE",
    "INITCAP",
    "EDIT_DISTANCE",
    "TO_BASE32",
    "FROM_BASE32",
    "FORMAT",
    "REGEXP_EXTRACT",
    "REGEXP_SUBSTR",
    "REGEXP_INSTR",
    "REGEXP_EXTRACT_ALL",
];
/// The divergence NORMALIZE and NORMALIZE_AND_CASEFOLD rely on: DuckDB normalizes only to NFC, by an older Unicode, and folds no case beyond its lower.
pub const UNICODE_NORMALIZATION_DIVERGENCE: &str = "unicode_normalization";
/// The divergence UPPER and LOWER of a STRING rely on: a character Unicode cases to several, or that DuckDB's older tables case otherwise.
pub const SPECIAL_CASING_DIVERGENCE: &str = "special_casing";
/// The divergence SUM of INT64 or NUMERIC relies on: it raises where a running total leaves the range in some order of the rows, or DuckDB's accumulator.
pub const SUM_RANGE_DIVERGENCE: &str = "sum_range";
/// Raise when ties can change the returned array.
pub const ARRAY_AGG_ORDER: &str = "array_agg_order";
/// Raise when ties can change the concatenated string.
pub const LISTAGG_ORDER: &str = "listagg_order";
/// Explicit permission to collect elements in DuckDB's input order.
pub const ARRAY_AGG_ANY_ORDER: &str = "array_agg_any_order";
/// Accept a different concatenation order.
pub const LISTAGG_ANY_ORDER: &str = "listagg_any_order";
/// Explicit permission to substitute exact aggregates for sketch estimates.
pub const ESTIMATE: &str = "estimate";
/// Accept WKT text in place of a spherical type in the final result.
pub const GEOGRAPHY_AS_TEXT: &str = "geography_as_text";
/// Bounds of coordinates that need no wrapping or pole adjustment.
pub const LONGITUDE_LIMIT: i32 = 180;
pub const LATITUDE_LIMIT: i32 = 90;
/// Explicit permission to use DuckDB's own accumulation order for floating results.
pub const FLOAT_SUM_ANY_ORDER: &str = "float_sum_any_order";
/// A running average may round even when the sum itself is exact.
pub const FLOAT_ORDER_ERROR: &str = "float_sum_order: no exact finite result is guaranteed; allow float_sum_any_order to use DuckDB's result";
/// The divergence the statistical aggregates rely on: FLOAT64 running sums BigQuery orders and rounds in a way it does not publish.
pub const FLOAT_AGGREGATE_DIVERGENCE: &str = "float_aggregate_order";
/// Raised where such an aggregate of finite FLOAT64 values is not finite: its sums overflowed, which DuckDB and BigQuery resolve apart.
pub const FLOAT_AGGREGATE_OVERFLOW_ERROR: &str = "statement unsupported: no recording shows what BigQuery returns where this aggregate's FLOAT64 sums overflow";
/// Raised where CORR's covariance is zero, where BigQuery documents NaN that no recording shows.
pub const CORR_ZERO_COVARIANCE_ERROR: &str = "statement unsupported: no recording shows what BigQuery's CORR returns where the covariance is zero";
/// The divergence a BYTES regular expression raises where Latin-1 and UTF-8 RE2 fold case apart.
pub const BYTES_CASE_FOLDING_DIVERGENCE: &str = "bytes_case_folding";
/// A pattern setting RE2's case-insensitive flag, as `(?i)` or `(?si:`.
pub const CASE_FLAG_PATTERN: &str = "\\(\\?[a-zA-Z]*i";
/// Text holding a character above 0x7F.
pub const NON_ASCII_PATTERN: &str = "[^\\x00-\\x7f]";
/// The construct the `special_casing` divergence names for UPPER.
pub const SPECIAL_CASING_CONSTRUCT_UPPER: &str = "fn:UPPER";
/// The construct the `special_casing` divergence names for LOWER.
pub const SPECIAL_CASING_CONSTRUCT_LOWER: &str = "fn:LOWER";
/// The whitespace BigQuery's TRIM removes, as a regular expression class.
pub const TRIM_SPACE_CLASS: &str = "[\\t\\n\\f\\r \\p{Z}]";
/// The whitespace FROM_BASE64 skips, as a regular expression class.
pub const BASE64_SPACE_CLASS: &str = "[\\t\\n\\v\\f\\r ]";
/// Base64 digits BigQuery reads once whitespace is skipped.
pub const BASE64_PATTERN: &str = "[A-Za-z0-9+/]*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?";
/// The digits of one base64 group.
pub const BASE64_QUAD: usize = 4;
/// The most `=` padding one base64 group takes.
pub const BASE64_MAX_PADDING: usize = 2;
/// Hex digits.
pub const HEX_PATTERN: &str = "[0-9A-Fa-f]*";
/// The largest ASCII code.
pub const ASCII_LIMIT: i64 = 127;
/// The largest Unicode code point.
pub const UNICODE_MAX: i64 = 0x10FFFF;
/// The surrogate code points, which are no characters.
pub const UNICODE_SURROGATES: (i64, i64) = (0xD800, 0xDFFF);
/// The message of a guard raising for a negative LEFT length.
pub const LEFT_ERROR: &str = "argument rejected: Second argument in LEFT() cannot be negative";
/// The message of a guard raising for a negative RIGHT length.
pub const RIGHT_ERROR: &str = "argument rejected: Second argument in RIGHT() cannot be negative";
/// The message of a guard raising for a negative REPEAT count.
pub const REPEAT_ERROR: &str =
    "argument rejected: Second argument (repeat count) for REPEAT cannot be negative";
/// The message of a guard raising for a negative LPAD or RPAD size.
pub const PAD_SIZE_ERROR: &str =
    "argument rejected: Second argument (output size) for LPAD/RPAD cannot be negative";
/// The message of a guard raising for an empty LPAD or RPAD pattern.
pub const PAD_EMPTY_ERROR: &str =
    "argument rejected: Third argument (pad pattern) for LPAD/RPAD cannot be empty";
/// The message of a guard raising for bytes or text above 0x7F under FORMAT 'ASCII'.
pub const ASCII_FORMAT_ERROR: &str = "argument rejected: Failed to decode invalid ASCII string";
/// The message of a guard raising for a character twice in TRANSLATE's source.
pub const TRANSLATE_ERROR: &str =
    "argument rejected: Duplicate character in TRANSLATE source characters";
/// The message of a guard raising for a negative EDIT_DISTANCE max_distance.
pub const MAX_DISTANCE_ERROR: &str = "argument rejected: max_distance must be non-negative";
/// The message of a guard raising for text that is no base32.
pub const BASE32_ERROR: &str = "argument rejected: Failed to decode invalid base32 string";
/// Base32's digits, in value order.
pub const BASE32_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
/// The bits one base32 digit holds.
pub const BASE32_BITS: usize = 5;
/// The digits of one padded base32 group.
pub const BASE32_GROUP: usize = 8;
/// The digit counts a base32 group may end with.
pub const BASE32_TAILS: &str = "(0, 2, 4, 5, 7)";
/// The most distinct characters EDIT_DISTANCE maps to one-byte characters for DuckDB's byte-wise levenshtein.
pub const EDIT_ALPHABET: i64 = 127;
/// The divergence EDIT_DISTANCE raises past EDIT_ALPHABET distinct characters.
pub const EDIT_ALPHABET_DIVERGENCE: &str = "edit_distance_alphabet";
/// INITCAP's default word delimiters besides whitespace, escaped for a regular expression class.
pub const INITCAP_DELIMITERS: &str = "\\[\\](){}/|\\\\<>!?@\"^#$&~_,.:;*%+\\-";
/// The tokenization function and the two supported analyzers.
pub const TEXT_ANALYZE: &str = "TEXT_ANALYZE";
/// Keep one nonempty token without normalization.
pub const NO_OP_ANALYZER: &str = "NO_OP_ANALYZER";
/// Split on log delimiters and lowercase ASCII letters.
pub const LOG_ANALYZER: &str = "LOG_ANALYZER";
/// The named arguments a call takes, by function, name and position.
pub const NAMED_ARGUMENTS: &[(&str, &str, usize)] = &[
    ("EDIT_DISTANCE", "max_distance", 2),
    (TEXT_ANALYZE, "analyzer", 1),
];
/// LOG_ANALYZER consumes the longest encoded delimiter before a bare percent sign.
pub const LOG_DELIMITERS: &str =
    r#"%(?:252[06]|2[01689bc]|3[abd]|7c|5[bd]|0a)|[\[\]<>(){}|!;,'"*&?+/:=@.$%\\_\n\r\t -]"#;
/// The message of a guard raising for an INSTR position of 0.
pub const POSITION_ERROR: &str = "argument rejected: Position must be non-zero";
/// The message of a guard raising for an INSTR occurrence below 1.
pub const OCCURRENCE_ERROR: &str = "argument rejected: Occurrence must be positive";
/// The message of a guard raising for a REGEXP_EXTRACT, REGEXP_SUBSTR or REGEXP_INSTR position below 1.
pub const POSITIVE_POSITION_ERROR: &str = "argument rejected: Position must be positive";
/// The message of a guard raising for a regular expression of more than one capturing group passed to an extraction function.
pub const EXTRACTION_GROUPS_ERROR: &str = "argument rejected: Regular expressions passed into extraction functions must not have more than 1 capturing group";
/// Raised where DuckDB found an empty match among those a REGEXP_ function reads, where BigQuery steps past one and stops at the end of the text otherwise.
pub const REGEXP_EMPTY_MATCH_ERROR: &str = "statement unsupported: an empty match, which BigQuery's regular expressions step past and stop after otherwise than DuckDB's";
/// Raised where REGEXP_INSTR's capturing group matched text found more than once in its match, so its position there is unknown to DuckDB's regular expressions.
pub const REGEXP_INSTR_GROUP_ERROR: &str = "statement unsupported: REGEXP_INSTR of a capturing group whose text appears more than once in its match, where DuckDB's regular expressions do not report the group's position";
/// The lambda parameter INSTR's occurrence lists name, renamed when an argument's SQL holds it.
pub const POSITION_PARAMETER: &str = "i";
/// The lambda parameter naming a character where FORMAT's `%T` writes a STRING as a literal, with POSITION_PARAMETER its position, renamed when an argument's SQL holds it.
pub const FORMAT_CHARACTER_PARAMETER: &str = "c";
/// A run of a FORMAT pattern's text: characters other than `%`, and `%%`.
pub const FORMAT_TEXT_RUN: &str = "(?:[^%]|%%)*";
/// The conversions of an INT64 that DuckDB's printf writes as BigQuery's FORMAT does, as a capturing group: `%d` or `%i` with one flag and a width, or `%x`, `%X` or `%o` with `#`, `-` or `0` and a width, whose value must not be negative.
pub const FORMAT_INTEGER_CONVERSION: &str =
    "(%(?:[-+ 0]?(?:[1-9][0-9]*)?[di]|#?[-0]?(?:[1-9][0-9]*)?[xXo]))";
/// The conversion of a STRING that DuckDB's printf writes as BigQuery's FORMAT does, as a capturing group: `%s` left-justified or not, with a width and a precision.
pub const FORMAT_STRING_CONVERSION: &str = r"(%-?(?:[1-9][0-9]*)?(?:\.[0-9]+)?s)";
/// The messages of guards raising BigQuery's errors for a FORMAT pattern with more or fewer conversions than arguments.
pub const FORMAT_TOO_FEW_ERROR: &str = "argument rejected: Too few arguments to FORMAT";
pub const FORMAT_TOO_MANY_ERROR: &str = "argument rejected: Too many arguments to FORMAT";
/// Raised where a FORMAT pattern known only as the query runs holds a conversion DuckDB's printf may write otherwise than BigQuery.
pub const FORMAT_PATTERN_ERROR: &str = "statement unsupported: a FORMAT pattern known only as the query runs, with a conversion DuckDB's printf may write otherwise than BigQuery";
/// Raised where such a pattern's %x, %X or %o writes a negative INT64, which BigQuery writes as a sign and the magnitude's digits.
pub const FORMAT_NEGATIVE_ERROR: &str = "statement unsupported: %x, %X or %o of a negative INT64 in a FORMAT pattern known only as the query runs";
/// The lambda parameter naming the escaped STRING `%T` then quotes.
pub const FORMAT_TEXT_PARAMETER: &str = "e";
/// The opt-in for DuckDB's floating-point printf conventions.
pub const FLOAT_FORMAT: &str = "float_format";
/// Why FORMAT's `%f`, `%e` and `%g` are refused.
pub const FORMAT_FLOAT_REASON: &str = "%f, %e or %g, of any argument type, whose last digit BigQuery rounds otherwise than DuckDB's printf: FORMAT('%.2f', 0.125) is 0.13 in BigQuery and 0.12 in DuckDB";
/// The most bytes BigQuery's LPAD, RPAD and REPEAT write.
pub const OUTPUT_LIMIT: i64 = 1_048_576;
/// The most bytes one UTF-8 character takes.
pub const UTF8_WIDTH: i64 = 4;
/// The message of a guard raising for an LPAD or RPAD output beyond OUTPUT_LIMIT.
pub const PAD_OUTPUT_ERROR: &str =
    "argument rejected: Output of LPAD/RPAD exceeds max allowed output size of 1MB";
/// The message of a guard raising for a REPEAT output beyond OUTPUT_LIMIT.
pub const REPEAT_OUTPUT_ERROR: &str =
    "argument rejected: Output of REPEAT exceeds max allowed output size of 1MB";
/// The message of a guard raising for a negative SUBSTR length.
pub const SUBSTR_ERROR: &str = "argument rejected: Third argument in SUBSTR() cannot be negative";
/// The message of a guard raising for text that is no hex digits.
pub const HEX_ERROR: &str = "argument rejected: Failed to decode invalid hexadecimal string";
/// The message of a guard raising for text that is no base64.
pub const BASE64_ERROR: &str = "argument rejected: Failed to decode invalid base64 string";
/// The message of a guard raising for ASCII of text starting with another character.
pub const ASCII_ERROR: &str =
    "argument rejected: Argument to ASCII is not a structurally valid ASCII string";
/// The message of a guard raising for CHR of a number that is no code point.
pub const CODEPOINT_ERROR: &str = "argument rejected: Invalid codepoint";
/// A number beyond its type's range.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// Division or modulo by zero.
const DIVISION_BY_ZERO: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// An argument outside a function's domain.
const INVALID_ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// Text that is not a number.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// Text that is not a BOOL.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};
/// Text that is not a DATE.
const DATE_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::DateText,
    snowflake: &[],
};
/// Text that is not a DATETIME or TIMESTAMP.
const TIMESTAMP_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimestampText,
    snowflake: &[],
};
/// Text that is not a TIME.
const TIME_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimeText,
    snowflake: &[],
};
/// A value a column's limit rejects.
const CONSTRAINT: FailureMode = FailureMode {
    kind: ErrorKind::ConstraintViolation,
    snowflake: &[],
};
/// Text that is not JSON.
const JSON_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::JsonParse,
    snowflake: &[],
};
/// The errors each rule raises where BigQuery raises the same kind.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (AGGREGATE_RULE, &[OVERFLOW]),
    (ARRAY_RULE, &[INVALID_ARGUMENT]),
    (ARITHMETIC_RULE, &[OVERFLOW, DIVISION_BY_ZERO]),
    (BITWISE_RULE, &[INVALID_ARGUMENT]),
    (
        CONDITIONAL_RULE,
        &[FailureMode {
            kind: ErrorKind::UserRaised,
            snowflake: &[],
        }],
    ),
    (DML_RULE, &[CONSTRAINT, INVALID_ARGUMENT]),
    (JSON_RULE, &[JSON_TEXT]),
    (
        CAST_RULE,
        &[
            OVERFLOW,
            NUMBER_TEXT,
            BOOLEAN_TEXT,
            DATE_TEXT,
            TIMESTAMP_TEXT,
            TIME_TEXT,
            INVALID_ARGUMENT,
        ],
    ),
    (
        MATH_RULE,
        &[OVERFLOW, DIVISION_BY_ZERO, INVALID_ARGUMENT, NUMBER_TEXT],
    ),
    (STRING_RULE, &[INVALID_ARGUMENT]),
    (SUBQUERY_RULE, &[INVALID_ARGUMENT]),
    (
        TEMPORAL_RULE,
        &[OVERFLOW, INVALID_ARGUMENT, DIVISION_BY_ZERO],
    ),
];
/// The rule writing a date, datetime, time, timestamp, interval or range literal or cast.
pub const TEMPORAL_RULE: &str = "bigquery.temporal";
/// The rule of the NET functions over IP addresses.
pub const NET_RULE: &str = "bigquery.net";
/// The rule building STRUCT values and reading their fields.
pub const STRUCT_RULE: &str = "bigquery.struct";
/// The message of a guard raising BigQuery's interval range error.
pub const INTERVAL_ERROR: &str =
    "argument rejected: Interval field is out of range; error in INTERVAL expression";
/// The word a range literal writes for a missing bound.
pub const UNBOUNDED: &str = "UNBOUNDED";
/// BigQuery's last year, month, day of a month, hour and minute or second.
pub const MAX_YEAR: i64 = 9999;
pub const MAX_MONTH: i64 = 12;
pub const MAX_DAY: i64 = 31;
pub const MAX_HOUR: i64 = 23;
pub const MAX_MINUTE: i64 = 59;
/// The digits after the point of a microsecond and of a nanosecond.
pub const MICRO_DIGITS: usize = 6;
pub const NANO_DIGITS: usize = 9;
/// The largest magnitude of each interval field BigQuery holds: months, days, and microseconds of its time.
pub const MONTH_LIMIT: i64 = 120_000;
pub const DAY_LIMIT: i64 = 3_660_000;
pub const MICROS_LIMIT: i64 = 316_224_000_000_000_000;
/// How many months a year and a quarter are, and days a week.
pub const MONTHS_PER_YEAR: i64 = 12;
pub const MONTHS_PER_QUARTER: i64 = 3;
pub const DAYS_PER_WEEK: i64 = 7;
/// Microseconds in an hour, a minute, a second and a millisecond.
pub const MICROS_PER_HOUR: i64 = 3_600_000_000;
pub const MICROS_PER_MINUTE: i64 = 60_000_000;
pub const MICROS_PER_SECOND: i64 = 1_000_000;
pub const MICROS_PER_MILLI: i64 = 1_000;
/// February, the last month a civil-day count shifts into the year before.
pub const FEBRUARY: i64 = 2;
/// Positions of the day, hour and second parts in an interval's `Year` to `Second` sequence.
pub const DAY_PART: usize = 2;
pub const HOUR_PART: usize = 3;
pub const SECOND_PART: usize = 5;
/// The range function that reads a range's lower bound.
pub const RANGE_START: &str = "RANGE_START";
/// The message of the guard raising BigQuery's error for RANGE whose start is not before its end.
pub const RANGE_ORDER_ERROR: &str =
    "argument rejected: Range start element must be smaller than range end element";
/// The message of the guard raising BigQuery's error for RANGE_INTERSECT of ranges that do not overlap.
pub const RANGE_DISJOINT_ERROR: &str = "argument rejected: Provided RANGE inputs do not overlap";
/// The message of the guard raising BigQuery's error for GENERATE_RANGE_ARRAY of a range with a missing bound.
pub const RANGE_UNBOUNDED_ERROR: &str =
    "argument rejected: input RANGE cannot have UNBOUNDED endpoints";
/// The most ranges a GENERATE_RANGE_ARRAY converts; BigQuery's limit on an array's size is not published.
pub const RANGE_ARRAY_LIMIT: u32 = 100_000;
/// Raised where a GENERATE_RANGE_ARRAY would pass that limit.
pub const RANGE_ARRAY_ERROR: &str = "statement unsupported: a GENERATE_RANGE_ARRAY of more than 100000 ranges, beyond which BigQuery's limit is not known";
/// Raised for every row of a RANGE_SESSIONIZE partition holding a NULL range or one with a missing bound, whose sessions no recording shows.
pub const SESSION_UNBOUNDED_ERROR: &str = "statement unsupported: no recording shows how RANGE_SESSIONIZE sessionizes a NULL or unbounded range";
/// Microseconds in a day, the length BigQuery adds for a day of a TIMESTAMP range's step.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;
/// A range comparison that converting proves false.
pub const ALWAYS_FALSE: &str = "FALSE";
/// The message of a guard raising where a date, datetime or timestamp result leaves BigQuery's range of years 1 to 9999.
pub const DATE_RANGE_ERROR: &str = "Overflow: date or time value out of BigQuery's range";
/// The first and last day, instant and wall clock BigQuery holds, as DuckDB literals.
pub const MIN_DATE_SQL: &str = "DATE '0001-01-01'";
pub const MAX_DATE_SQL: &str = "DATE '9999-12-31'";
pub const MIN_DATETIME_SQL: &str = "TIMESTAMP '0001-01-01 00:00:00'";
pub const MAX_DATETIME_SQL: &str = "TIMESTAMP '9999-12-31 23:59:59.999999'";
pub const MIN_TIMESTAMP_SQL: &str = "TIMESTAMPTZ '0001-01-01 00:00:00+00'";
pub const MAX_TIMESTAMP_SQL: &str = "TIMESTAMPTZ '9999-12-31 23:59:59.999999+00'";
/// The days and microseconds since 1970-01-01 of BigQuery's first and last day and instant.
pub const UNIX_DATE_MIN: i64 = -719_162;
pub const UNIX_DATE_MAX: i64 = 2_932_896;
pub const MIN_UNIX_MICROS: i64 = -62_135_596_800_000_000;
pub const MAX_UNIX_MICROS: i64 = 253_402_300_799_999_999;
/// Microseconds in a second and a millisecond, as SQL text.
pub const MICROS_PER_SECOND_TEXT: &str = "1000000";
pub const MICROS_PER_MILLI_TEXT: &str = "1000";
/// The function that returns the last day of a period.
pub const LAST_DAY_NAME: &str = "LAST_DAY";
/// The message of a guard raising where BigQuery moves a TIMESTAMP by an INTERVAL with months.
pub const TIMESTAMP_MONTHS_ERROR: &str = "argument rejected: TIMESTAMP +/- INTERVAL is not supported for intervals with non-zero MONTH or YEAR part";

/// The parser's name of the JSON type, which a statement's constructs key as a cast to `VARIANT`.
pub const JSON_TYPE_NAME: &str = "json";

/// The cast key of a cast to JSON.
pub const JSON_CAST_KEY: &str = "VARIANT";
/// The rule converting the JSON type and its functions.
pub const JSON_RULE: &str = "bigquery.json";
/// The divergence the JSON functions rely on: DuckDB writes some JSON text otherwise than BigQuery, where the converted SQL raises.
pub const JSON_TEXT_FORM_DIVERGENCE: &str = "json_text_form";
/// The construct the `json_text_form` divergence names for a JSON subscript.
pub const JSON_SUBSCRIPT_CONSTRUCT: &str = "node:subscript";
/// A JSON string in any spelling.
pub const JSON_STRING_PATTERN: &str = r#""(?:[^"\\]|\\.)*""#;
/// A JSON string as DuckDB writes one BigQuery writes alike: its only `\u` escapes those of control characters whose hex has no letter.
pub const JSON_PLAIN_STRING_PATTERN: &str = r#""(?:[^"\\]|\\[^u]|\\u00[01][0-9])*""#;
/// What is left of JSON text DuckDB wrote, once its plain strings are dropped, that BigQuery writes otherwise: an escape, a number in scientific form, from 1e15 or below 1e-4, or a non-finite number.
pub const JSON_REWRITTEN_PATTERN: &str = r"\\u|[0-9][eE]|[0-9]{16}\.|(?:^|[^0-9.])-?0\.0000|[NI]";
/// Strings, whitespace and the letters of NaN and Infinity in JSON text; replaced by `\1\2\2`, strings stay, whitespace goes and such a letter doubles, so the text equals DuckDB's writing of it only where BigQuery keeps the same text.
pub const JSON_SPACE_PATTERN: &str = r#"("(?:[^"\\]|\\.)*")|[ \t\n\r]+|([NI])"#;
/// The replacement [`JSON_SPACE_PATTERN`] takes.
pub const JSON_SPACE_REPLACEMENT: &str = r"\1\2\2";
/// Text that starts like a JSON value, which BigQuery may read in part where it is no valid JSON.
pub const JSON_VALUE_START: &str = r#"^[ \t\n\r]*[-0-9{\["tfn]"#;
/// What is left of JSON text, once each string is emptied, that DuckDB reads but BigQuery's PARSE_JSON rejects: a non-finite number or a trailing comma.
pub const JSON_LENIENT_PATTERN: &str = r"(?i:nan|inf)|,[ \t\n\r]*[\]}]";
/// A number of 16 or more significant digits, which may not round-trip through a double; one of at most 15 always does.
pub const JSON_WIDE_NUMBER_PATTERN: &str = r"[1-9](?:\.?[0-9]){15}";
/// The largest magnitude of an INT64 BigQuery writes in JSON as a number when asked to keep numbers a double holds exactly.
pub const JSON_EXACT_INTEGER: i64 = 9_007_199_254_740_992;
/// The message of a guard raising for a NULL JSON_OBJECT key.
pub const JSON_KEY_ERROR: &str = "argument rejected: A key cannot be NULL";
/// The message of a guard raising where INT64, FLOAT64, BOOL or STRING reads JSON of another type.
pub const JSON_READ_ERROR: &str = "argument rejected: The provided JSON input is not";
/// Text LAX_INT64 reads as a decimal number, its digits past the 18th after the point dropped, which keeps rounding to an integer exact.
pub const LAX_DECIMAL_TEXT: &str =
    r"^[ \t\n\r]*([+-]?(?:[0-9]+\.?[0-9]{0,18}|\.[0-9]{1,18}))[0-9]*[ \t\n\r]*$";
/// Number text with an exponent, which LAX_INT64 reads exactly and DuckDB's DECIMAL rounds first.
pub const LAX_EXPONENT_TEXT: &str =
    r"^[ \t\n\r]*[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)[eE][+-]?[0-9]+[ \t\n\r]*$";
/// Text LAX_FLOAT64 reads as a double.
pub const LAX_FLOAT_TEXT: &str = r"^[ \t\n\r]*([+-]?(?:(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?|(?i:inf|infinity|nan)))[ \t\n\r]*$";
/// Hexadecimal text, which LAX_FLOAT64 reads as a number and DuckDB as none.
pub const LAX_HEX_TEXT: &str = r"^[ \t\n\r]*[+-]?0[xX]";
/// Null elements of JSON arrays outside strings; replaced by `\1\2\3`, strings stay and the elements go.
pub const JSON_ARRAY_NULLS_PATTERN: &str = r#"("(?:[^"\\]|\\.)*")|(\[)(?:null(?:,|(\])))+|,null"#;
/// The replacement [`JSON_ARRAY_NULLS_PATTERN`] takes.
pub const JSON_ARRAY_NULLS_REPLACEMENT: &str = r"\1\2\3";
/// The message of a guard raising where PARSE_JSON rejects text DuckDB reads as JSON: a non-finite number or a trailing comma.
pub const JSON_LENIENT_ERROR: &str =
    "Malformed JSON: BigQuery reads no NaN, Infinity or trailing comma";
/// The rule converting a statement that creates, changes or drops a dataset, table or view.
pub const DDL_RULE: &str = "bigquery.ddl";
/// The rule converting INSERT, UPDATE, DELETE, MERGE and TRUNCATE TABLE.
pub const DML_RULE: &str = "bigquery.dml";
/// The most digits after the point of a NUMERIC, which a NUMERIC(P, S) column's S may not pass.
pub const NUMERIC_COLUMN_SCALE: u64 = 9;
/// The most integer digits of a NUMERIC, which a NUMERIC(P, S) column's P - S may not pass; DuckDB's DECIMAL(38, 9) holds no more.
pub const NUMERIC_INTEGER_DIGITS: u64 = 29;
/// The rule converting BEGIN, COMMIT and ROLLBACK.
pub const TRANSACTION_RULE: &str = "bigquery.transaction";
/// The rule converting a description set with OPTIONS to a DuckDB comment.
pub const COMMENT_RULE: &str = "bigquery.comment";
/// The rule converting a probe of an effect case's state.
pub const PROBE_RULE: &str = "bigquery.probe";
/// The dataset a statement names no dataset in: the recorder's default dataset, DuckDB's default schema.
pub const DEFAULT_DATASET: &str = "main";
/// What a statement converts to when it changes nothing a probe or a later statement reads on DuckDB: it reports no count.
pub const INERT_STATEMENT: &str = "CHECKPOINT";
/// The probe reading the default dataset's tables and views.
pub const TABLES_PROBE: &str = "tables";
/// The probe reading a relation's comments.
pub const COMMENTS_PROBE: &str = "comments";
/// The one option a table, view or column takes that DuckDB stores: its description, as a comment.
pub const DESCRIPTION_OPTION: &str = "description";
/// The DuckDB query listing the default schema's tables and views, each as `table` or `view`, as the BigQuery tables probe lists them.
pub const DUCKDB_TABLES_QUERY: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name FROM information_schema.tables \
     WHERE table_catalog = current_database() AND table_schema = 'main' ORDER BY kind, name";
/// The `ALTER TABLE` actions whose `IF [NOT] EXISTS` form is told apart by differing from the plain one.
pub const ADD_COLUMN_ACTION: &str = "ADD COLUMN";
pub const DROP_COLUMN_ACTION: &str = "DROP COLUMN";
pub const RENAME_COLUMN_ACTION: &str = "RENAME COLUMN";
pub const ADD_CONSTRAINT_ACTION: &str = "ADD CONSTRAINT";
pub const DROP_PRIMARY_KEY_ACTION: &str = "DROP PRIMARY KEY";
pub const DROP_CONSTRAINT_ACTION: &str = "DROP CONSTRAINT";
/// The statement kind of `DROP TABLE FUNCTION`, unlike `drop_function` of a scalar one.
pub const DROP_OBJECT_KIND: &str = "drop_object";
/// The statement kind of `TRUNCATE TABLE`.
pub const TRUNCATE_KIND: &str = "truncate";
/// The statement kind of `ALTER TABLE` and `ALTER VIEW`.
pub const ALTER_OBJECT_KIND: &str = "alter_object";
/// The statement kind of `DROP VIEW`, unlike `drop_table`.
pub const DROP_VIEW_KIND: &str = "drop_view";
/// The aggregate taking a LIMIT as ARRAY_AGG and ARRAY_CONCAT_AGG do.
pub const STRING_AGG_NAME: &str = "STRING_AGG";
/// The aggregate of a row's value where another is greatest, unlike MIN_BY.
pub const MAX_BY_NAME: &str = "MAX_BY";
/// The aggregate taking `HAVING MAX` or `HAVING MIN`.
pub const ANY_VALUE_NAME: &str = "ANY_VALUE";
/// The approximate aggregate with explicit NULL treatment.
pub const APPROX_QUANTILES_NAME: &str = "APPROX_QUANTILES";
/// The function setting a STRING's collation.
pub const COLLATE_NAME: &str = "COLLATE";
/// The function building a STRUCT from its arguments.
pub const STRUCT_NAME: &str = "STRUCT";
/// The JSON functions reading a JSONPath's `['key']` as BigQuery's legacy JSONPath does.
pub const JSON_EXTRACT_NAME: &str = "JSON_EXTRACT";
pub const JSON_EXTRACT_SCALAR_NAME: &str = "JSON_EXTRACT_SCALAR";
/// The conversion from JSON taking a `wide_number_mode`.
pub const FLOAT64_NAME: &str = "FLOAT64";
/// The function that is a JSON function only of a JSON value.
pub const STRING_NAME: &str = "STRING";
/// The `wide_number_mode` rounding a number a FLOAT64 cannot hold exactly.
pub const ROUND_WIDE_NUMBERS: &str = "round";
/// The `wide_number_mode` rejecting a number a FLOAT64 cannot hold exactly.
pub const EXACT_WIDE_NUMBERS: &str = "exact";
/// The first character JSON text holds without an escape; those before it are control characters.
pub const JSON_FIRST_PRINTABLE: u32 = 0x20;
/// The same, as a byte.
pub const JSON_FIRST_PRINTABLE_BYTE: u8 = 0x20;
/// The base of a hexadecimal digit.
pub const HEX_BASE: u32 = 16;
/// The greatest hexadecimal digit written as a decimal digit, above which it is a letter.
pub const LAST_DECIMAL_DIGIT: u32 = 9;
/// The function returning a match's position, which an empty match leaves alone.
pub const REGEXP_INSTR_NAME: &str = "REGEXP_INSTR";
/// The percentile function interpolating between values, unlike PERCENTILE_DISC.
pub const PERCENTILE_CONT_NAME: &str = "PERCENTILE_CONT";
/// The characters of a SOUNDEX code: its first letter and three digits.
pub const SOUNDEX_LENGTH: usize = 4;
/// FORMAT's flag padding a number with zeros, as its C flags write it.
pub const ZERO_FLAG: &str = "0";
/// Columns a query reads under names it need not write: an UNNEST's `WITH OFFSET` and RANGE_SESSIONIZE's session.
pub const IMPLICIT_COLUMNS: [&str; 2] = ["offset", "session_range"];
/// The head of a MERGE clause on a matched target row.
pub const MATCHED_HEAD: &str = "WHEN MATCHED";
/// The keyword opening a MERGE clause's UPDATE action.
pub const UPDATE_KEYWORD: &str = "UPDATE";
