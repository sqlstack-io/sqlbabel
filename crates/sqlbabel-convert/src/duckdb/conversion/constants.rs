//! The rules of DuckDB conversion: their names, the messages their guards raise and the limits they keep.

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 128;
/// At this row bound with 32-bit values, n²·max(|x|)² stays below 10^25 before rounding.
#[cfg(feature = "databricks")]
pub(crate) const VARIANCE_ROWS: usize = 1000;
/// With at most 1,000 rows, the squared sum in half units is below 2^42.
#[cfg(feature = "databricks")]
pub(crate) const VARIANCE_WHOLE_DIGITS: usize = 3;
#[cfg(feature = "databricks")]
pub(crate) const QUOTIENT_SITE_DIGITS: usize = 12;
/// DuckDB counts leading zeros when binding a JSON path index.
#[cfg(feature = "databricks")]
pub(crate) const JSON_PATH_INDEX_DIGITS: usize = 19;
/// Bounds on closed metric patterns. Two counted levels must stay under RE2's limit of 1000.
pub(crate) const METRIC_PATTERN_BYTES: usize = 512;
pub(crate) const METRIC_REPEAT_LIMIT: u8 = 31;
/// With fewer than 1,000 rows the smallest nonzero percentage exceeds 0.1.
pub(crate) const PERCENT_POPULATION_LIMIT: usize = 1000;
/// Maximum number of characters in a Snowflake identifier.
pub const SNOWFLAKE_IDENTIFIER_LIMIT: usize = 255;
/// DuckDB trims Unicode space separators by default. Snowflake trims only U+0020.
pub(crate) const SPACE_SEPARATORS: &str = " \u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{202f}\u{205f}\u{3000}";
/// Decimal digits that survive a round trip through DOUBLE.
pub const DOUBLE_DECIMAL_DIGITS: u8 = 15;
/// The rule writing the input fixture: a `UNION ALL` of one-row `SELECT`s of typed constants, written as `UNNEST` of an array of STRUCTs where it holds two rows or more.
pub const FIXTURE_RULE: &str = "duckdb.fixture";
/// The rule writing a query block over the fixture: its select list, `WHERE` and `ORDER BY`.
pub const QUERY_RULE: &str = "duckdb.query";
/// The rule writing an aggregate over a group's rows.
pub const AGGREGATE_RULE: &str = "duckdb.aggregate";
/// Operand names a writer substitutes into a reader block to match that block's formula.
pub(crate) const STEP_HOLES: [&str; 4] = [
    "sqlbabel_step_0",
    "sqlbabel_step_1",
    "sqlbabel_step_2",
    "sqlbabel_step_3",
];
/// The operator a reader weekday shift uses toward later dates.
pub(crate) const FOLLOWING_DIRECTION: &str = "+";
/// The operator a reader weekday shift uses toward earlier dates.
pub(crate) const PRECEDING_DIRECTION: &str = "-";
/// DuckDB's list map, whose one-element form applies a lambda to a single value.
pub(crate) const LIST_TRANSFORM: &str = "list_transform";
/// DuckDB's longitude of an H3 cell centre; its sibling reads the latitude.
pub(crate) const H3_CELL_TO_LNG: &str = "h3_cell_to_lng";
/// DuckDB's H3 cell from a latitude, longitude and resolution.
pub(crate) const H3_LATLNG_TO_CELL: &str = "h3_latlng_to_cell";
/// DuckDB's H3 grid distance between two cells.
pub(crate) const H3_GRID_DISTANCE: &str = "h3_grid_distance";
/// DuckDB's H3 cell boundary as WKT, whose vertex count alone is portable.
pub(crate) const H3_CELL_TO_BOUNDARY_WKT: &str = "h3_cell_to_boundary_wkt";
/// DuckDB's text split, used here to count boundary vertices.
pub(crate) const STRING_SPLIT: &str = "string_split";
/// The separator between WKT boundary vertices.
pub(crate) const VERTEX_SEPARATOR: &str = ",";
/// DuckDB's count of a map's entries.
pub(crate) const CARDINALITY: &str = "cardinality";
/// DuckDB's read of the value a map holds at a key.
pub(crate) const MAP_EXTRACT_VALUE: &str = "map_extract_value";
/// DuckDB's extraction of every regular expression match from a text.
pub(crate) const REGEXP_EXTRACT_ALL: &str = "regexp_extract_all";
/// A plain decimal numeral whose matches parse to the same DOUBLE on both engines.
pub(crate) const DECIMAL_NUMERAL_PATTERN: &str = r"-?[0-9]{1,3}(?:\.[0-9]{1,9})?";
/// The rule writing `GROUP BY`, its grouping sets and `HAVING`.
pub const GROUPING_RULE: &str = "duckdb.grouping";
/// The rule writing a window function over `OVER (...)`, `QUALIFY` and a named window written out in place.
pub const WINDOW_RULE: &str = "duckdb.window";
/// The rule writing a literal.
pub const LITERAL_RULE: &str = "duckdb.literal";
/// The rule writing `CAST`, `TRY_CAST` and `::`.
pub const CAST_RULE: &str = "duckdb.cast";
/// The rule writing DuckDB's lists as BigQuery's arrays.
pub const LIST_RULE: &str = "duckdb.list";
/// The rule writing DuckDB's STRUCTs as BigQuery's STRUCTs.
pub const STRUCT_RULE: &str = "duckdb.struct";
/// The type name a cast to a STRUCT or TUPLE serialises.
pub const STRUCT_TYPE: &str = "struct";
/// The divergence of a NULL list in a result column, which BigQuery returns as an empty array: the converted SQL raises there instead.
pub const NULL_LIST_DIVERGENCE: &str = "null_list_raise";
/// The guard's message where a result column's list is NULL, which BigQuery cannot return.
pub const NULL_LIST_ERROR: &str =
    "BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned";
/// The divergence of a NULL element in a result column's list, on which BigQuery raises its own error.
pub const NULL_ELEMENT_DIVERGENCE: &str = "null_element_raise";
/// The divergence of list_resize and repeat building their positions with GENERATE_ARRAY, which raises past 1,048,576 elements.
pub const LIST_SIZE_DIVERGENCE: &str = "list_size_raise";
/// The divergence of a recursive CTE BigQuery stops with an error after 500 iterations, where DuckDB keeps going.
pub const RECURSION_DIVERGENCE: &str = "recursion_limit_raise";
/// The divergence of a regex split raising on text that holds a NUL, the character the conversion splits at.
pub const NUL_TEXT_DIVERGENCE: &str = "nul_text_raise";
/// The guard's message where text split by a regular expression holds a NUL.
pub const NUL_TEXT_ERROR: &str = "BigQuery splits text by a regular expression here only where the text holds no NUL character, and this text holds one";
/// The guard's message where a vector function's list or array holds a NULL element, on which DuckDB raises.
pub const VECTOR_NULL_ERROR: &str =
    "Invalid Input Error: a vector function argument can not contain NULL values";
/// The guard's message where a vector function's two lists differ in length, on which DuckDB raises.
pub const VECTOR_DIMENSION_ERROR: &str = "Invalid Input Error: list dimensions must be equal";
/// The guard's message where a vector function's elements are not all exact in every order of addition.
pub const VECTOR_SUM_ORDER_ERROR: &str = "float_sum_order: BigQuery computes this vector function as DuckDB does only where every element is a whole multiple of 2^-16 and each sum of squares or products stays below 2^20";
/// The guard's message where a DOUBLE list sum or average is not exact in every order of addition.
pub const LIST_SUM_ORDER_ERROR: &str = "float_sum_order: BigQuery sums these DOUBLE elements as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37";
/// The bound, 2^37, below which every sum of whole multiples of 2^-16 is exact.
pub const EXACT_SUM_LIMIT: f64 = 137_438_953_472.0;
/// The divergence of an integer list average, which DuckDB divides in long double and rounds again.
pub const AVERAGE_ROUNDING_DIVERGENCE: &str = "average_rounding_raise";
/// The guard's message where an integer list average might round twice in DuckDB.
pub const AVERAGE_ROUNDING_ERROR: &str = "average_rounding_raise: BigQuery divides the sum of an integer list by its count as DuckDB does only for fewer than 2,048 elements summing below 2^53";
/// The fewest elements whose integer average DuckDB's second rounding can change.
pub const AVERAGE_COUNT_LIMIT: u32 = 2_048;
/// The scale, 2^16, that makes every element a vector function sums exactly a whole number.
pub const EXACT_VECTOR_SCALE: f64 = 65_536.0;
/// The bound, 2^20, below which every sum of products of whole multiples of 2^-16 is exact.
pub const EXACT_VECTOR_LIMIT: f64 = 1_048_576.0;
/// The guard's message where a list cast to an array type has another length, on which DuckDB raises.
pub const ARRAY_SIZE_ERROR: &str =
    "Conversion Error: Cannot cast list with length other than the array size";
/// The most elements a DuckDB array type holds.
pub const MAX_ARRAY_SIZE: u64 = 100_000;
/// The most elements BigQuery's GENERATE_ARRAY returns.
pub const GENERATE_ARRAY_LIMIT: i128 = 1_048_576;
/// DuckDB's DConstants::MAX_VECTOR_SIZE, checked when reserving a list's child vector.
pub const MAX_VECTOR_SIZE: i128 = 1 << 37;
/// The aggregate whose uniform frequencies admit a cardinality lookup.
pub const ENTROPY: &str = "entropy";
/// Bound the number of scores emitted in the uniform entropy lookup.
pub const ENTROPY_KEY_LIMIT: u32 = 32;
/// The rule binding a lambda's parameters, or a comprehension's variables, to each element of a list.
pub const LAMBDA_RULE: &str = "duckdb.lambda";
/// The subset for which an ordered reduction preserves each intermediate result.
pub const LIST_REDUCE_REASON: &str = "list_reduce requires addition of the two lambda parameters over an INTEGER or DOUBLE list column with an optional INTEGER literal seed";
/// Why `list_distinct` and `list_intersect` refuse: DuckDB's docs leave their order to its hash.
pub const LIST_HASH_ORDER_REASON: &str = "DuckDB's documentation leaves the order of the elements open (\"Does not preserve the original order\"), so no rule writes the order DuckDB returns; within list_sort, length, list_unique or a containment test it converts";
/// DuckDB's error where `list_select` or `list_where` reads a NULL in its second list, which the converted SQL raises too.
pub const NULL_MASK_ERROR: &str =
    "Invalid Input Error: NULLs are not allowed as list elements in the second input parameter.";
/// DuckDB's error where `list_resize` is asked for a negative size.
pub const RESIZE_NEGATIVE_ERROR: &str = "Conversion Error: list_resize cannot take a negative size";
/// The most copies of a list `repeat` with a known count writes as ARRAY_CONCAT of the list.
pub const REPEAT_FOLD_LIMIT: i128 = 8;
/// The rule writing `+`, `-`, `*`, `/`, `//`, `%` and unary minus, raising where DuckDB raises.
pub const ARITHMETIC_RULE: &str = "duckdb.arithmetic";
/// The rule writing the bitwise operators.
pub const BITWISE_RULE: &str = "duckdb.bitwise";
/// The rule writing comparisons, `BETWEEN` and the `IS` tests.
pub const COMPARISON_RULE: &str = "duckdb.comparison";
/// The rule writing `AND`, `OR` and `NOT`.
pub const LOGIC_RULE: &str = "duckdb.logic";
/// The rule writing `CASE`, `IF`, `COALESCE`, `IFNULL`, `NULLIF`, `GREATEST` and `LEAST`.
pub const CONDITIONAL_RULE: &str = "duckdb.conditional";
/// The rule writing a mathematical function call.
pub const MATH_RULE: &str = "duckdb.math";
/// Below this magnitude, preserve the small correction to twice the input before log1p.
pub const ATANH_SMALL_INPUT: f64 = 0.5;
/// The rule writing a text or BLOB function call.
pub const TEXT_RULE: &str = "duckdb.text";
/// The divergence of a lower or upper guard raising on a character DuckDB and BigQuery map differently.
pub const CASE_RAISE_DIVERGENCE: &str = "case_raise";
/// The rule behind DuckDB's JSON, held as a BigQuery STRING and parsed where a function reads its structure.
pub const JSON_RULE: &str = "duckdb.json";
/// The divergence of BigQuery's JSON parser rejecting a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels, which DuckDB's reads.
pub const JSON_SYNTAX_RAISE_DIVERGENCE: &str = "json_syntax_raise";
/// DuckDB JSON functions with special NULL handling.
pub const JSON_GROUP_STRUCTURE: &str = "json_group_structure";
pub const JSON_CONTAINS: &str = "json_contains";
/// A guard's message where BigQuery cannot parse JSON text DuckDB reads.
pub const JSON_SYNTAX_ERROR: &str = "BigQuery cannot parse this JSON, which DuckDB reads: it holds a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels";
/// A guard's message where JSON text escapes a surrogate, which BigQuery's reads of JSON text decode as a replacement character.
pub const JSON_SURROGATE_ERROR: &str = "BigQuery reads an escaped surrogate in this JSON as a replacement character, where DuckDB reads the character a pair escapes and rejects a lone one";
/// What a BigQuery regular expression finds where JSON text escapes a surrogate: `\u` and a surrogate code unit after an even run of backslashes.
pub const JSON_SURROGATE_PATTERN: &str = r"(?:^|[^\\])(?:\\\\)*\\u[dD][89a-fA-F]";
/// The parts of a JSON string token: a `\u` escape, another escape, or a run of other characters.
pub const JSON_ESCAPE_PATTERN: &str = r"\\u[0-9a-fA-F]{4}|\\.|[^\\]+";
/// A guard's message where DuckDB rejects text as JSON, worded as DuckDB's own error.
pub const JSON_MALFORMED_ERROR: &str = "Conversion Error: Malformed JSON";
/// What a BigQuery regular expression finds in JSON text only DuckDB reads, read only once BigQuery's parser has failed: a comma before a closing bracket, NaN or Infinity in any case, a number with an exponent past 99 or 210 digits in a row, which every number past the double range has, or 501 opening brackets, which nesting past BigQuery's 500 levels needs.
pub const JSON_SYNTAX_PATTERN: &str =
    r"(?i),\s*[\]}]|\b(?:nan|inf|infinity)\b|\de\+?0*[1-9]\d{2,}|\d{210}|(?:[\[{][^\[{]*){501}";
/// How serde_json's error begins where JSON text nests past its 128 levels, too deep for it to tell whether DuckDB reads the text.
pub const SERDE_DEPTH_ERROR: &str = "recursion limit exceeded";
/// A JSON document's root as a BigQuery JSONPath literal, which reads the whole value.
pub const JSON_ROOT_PATH: &str = "'$'";
/// The largest integer DuckDB's json_type calls UBIGINT.
pub const UBIGINT_MAX: &str = "BIGNUMERIC '18446744073709551615'";
/// The divergence of a JSON number whose text DuckDB prints and BigQuery cannot write alike: a real whose shortest form has 16 significant digits, or one below the normal double range.
pub const JSON_NUMBER_RAISE_DIVERGENCE: &str = "json_number_raise";
/// The divergence of a DOUBLE whose text DuckDB writes and BigQuery cannot write alike: a NaN, a shortest form of 16 significant digits, or a value below the normal double range.
pub const DOUBLE_TEXT_DIVERGENCE: &str = "double_text_raise";
/// The guard's message where BigQuery cannot write a DOUBLE as text as DuckDB does.
pub const DOUBLE_PRINT_ERROR: &str = "DuckDB writes this DOUBLE as text in a form BigQuery cannot write: it is NaN, its shortest form has 16 significant digits or it is below 2.2e-308";
/// The known difference of reading JSON numbers with the text they are stored as, where DuckDB re-prints them.
pub const JSON_NUMBER_TEXT_DIVERGENCE: &str = "json_number_text";
/// The guard's message where BigQuery cannot print a JSON number as DuckDB does.
pub const JSON_NUMBER_ERROR: &str = "DuckDB prints this JSON number in a form BigQuery cannot write: its shortest form has 16 significant digits or it is below 2.2e-308; set json_number_text = true under [allow] in sqlbabel.toml to keep the number as stored";
/// The guard's message where a numeric cast reads a JSON value that is no number.
pub const JSON_NUMBER_KIND_ERROR: &str =
    "no rule reads a JSON string, boolean, array or object as a number";
/// A BigQuery regular expression that finds every token of minified JSON text: a string, a number, or the structure between them.
pub const JSON_TOKEN_PATTERN: &str = r#""(?:[^"\\]|\\.)*"|-?[0-9][0-9.eE+-]*|[^"0-9-]+"#;
/// A JSON number token DuckDB prints as `0`.
pub const JSON_NEGATIVE_ZERO: &str = "-0";
/// The JSON null token.
pub const JSON_NULL: &str = "null";
/// The smallest normal double, below which BigQuery prints fewer digits than DuckDB's shortest form.
pub const SMALLEST_NORMAL_DOUBLE: &str = "2.2250738585072014e-308";
/// The scale past which a JSON number's DECIMAL could round twice in BigQuery's BIGNUMERIC: 38 places less the 17 digits of a shortest double.
pub const JSON_DECIMAL_MAX_SCALE: u8 = 21;
/// The digits of the smallest whole JSON real DuckDB prints in exponent form, 1e21.
pub const JSON_EXPONENT_DIGITS: u8 = 21;
/// The guard's message where DuckDB casts a JSON real in exponent form to a DECIMAL it does not fit, as no BigQuery type can.
pub const JSON_DECIMAL_RANGE_ERROR: &str = "DuckDB casts this JSON number past the DECIMAL's range, which BigQuery cannot hold: DuckDB reads a number of 1e21 or more in exponent form without checking the precision";
/// The known difference of writing lower and upper as BigQuery's LOWER and UPPER, unguarded.
pub const CASE_MAPPING_DIVERGENCE: &str = "case_mapping";
/// How many characters DuckDB 2.0.0 and BigQuery lowercase differently, final sigma included; `LOWER_DIFFERS` holds them all.
pub const LOWER_DIFFERENT_CHARACTERS: usize = 57;
/// How many characters DuckDB 2.0.0 and BigQuery uppercase differently; `UPPER_DIFFERS` holds them all.
pub const UPPER_DIFFERENT_CHARACTERS: usize = 157;
/// The guard's message where DuckDB's lower and BigQuery's LOWER differ.
pub const LOWERCASE_ERROR: &str = "DuckDB and BigQuery lowercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery's result";
/// The guard's message where DuckDB's upper and BigQuery's UPPER differ.
pub const UPPERCASE_ERROR: &str = "DuckDB and BigQuery uppercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery's result";
/// Code point ranges holding every character whose lower case DuckDB 2.0.0 and BigQuery give differently, final sigma included.
pub const LOWER_DIFFERS: &[(u32, u32)] = &[
    (0x130, 0x130),
    (0x3a3, 0x3a3),
    (0x1c89, 0x1c89),
    (0xa7cb, 0xa7dc),
    (0x10d50, 0x10d65),
    (0x16ea0, 0x16eb8),
];
/// Code point ranges holding every character whose upper case DuckDB 2.0.0 and BigQuery give differently.
pub const UPPER_DIFFERS: &[(u32, u32)] = &[
    (0xdf, 0xdf),
    (0x149, 0x149),
    (0x19b, 0x19b),
    (0x1f0, 0x1f0),
    (0x264, 0x264),
    (0x390, 0x390),
    (0x3b0, 0x3b0),
    (0x587, 0x587),
    (0x1c8a, 0x1c8a),
    (0x1e96, 0x1e9a),
    (0x1f50, 0x1ffc),
    (0xa7cd, 0xa7db),
    (0xfb00, 0xfb17),
    (0x10d70, 0x10d85),
    (0x16ebb, 0x16ed3),
];
/// The node kind of a function call.
pub const FUNCTION_KIND: &str = "function";
/// The node of a `CASE` expression.
pub const CASE_KIND: &str = "case";
/// The node of `x IN (...)`.
pub const IN_KIND: &str = "in";
/// The frame bound at the current row, as the parse tree writes it.
pub const CURRENT_ROW_BOUND: &str = "CurrentRow";
/// A window frame bound at the partition's first row.
pub const UNBOUNDED_PRECEDING: &str = "UnboundedPreceding";
/// A window frame bound at the partition's last row.
pub const UNBOUNDED_FOLLOWING: &str = "UnboundedFollowing";
/// The node of an ordered-set aggregate, `percentile_cont(q) WITHIN GROUP (ORDER BY x)`.
pub const WITHIN_GROUP_KIND: &str = "within_group";
/// The caller accepts BigQuery's order for unordered collections.
pub const ARRAY_AGG_ANY_ORDER: &str = "array_agg_any_order";
/// The caller accepts BigQuery's order for unordered concatenation.
pub const LISTAGG_ANY_ORDER: &str = "listagg_any_order";
/// The caller accepts ordinary summation instead of compensated summation.
pub const UNCOMPENSATED_SUM: &str = "uncompensated_sum";
/// The caller accepts the target's floating accumulation order.
pub const FLOAT_SUM_ANY_ORDER: &str = "float_sum_any_order";
/// The caller accepts any order for distinct and intersected lists.
pub const LIST_ANY_ORDER: &str = "list_any_order";
/// The caller accepts BigQuery's floating-point accumulation for grouped statistics.
pub const STATISTIC_ROUNDING: &str = "statistic_rounding";
/// Return a BIT literal as text instead of a bit string.
pub const BIT_AS_TEXT: &str = "bit_as_text";
/// Maximum percentage for a sample.
pub const FULL_SAMPLE_PERCENT: u32 = 100;
/// Accept a fresh random sample drawn by BigQuery.
pub const SAMPLE_DIFFERENT_ROWS: &str = "sample_different_rows";
/// BigQuery drops decimal parameters from query results.
pub const NUMERIC_RESULT_PRECISION: &str = "numeric_result_precision";
/// BigQuery result times have at most six fractional digits.
pub const MICROSECOND_RESULT: &str = "microsecond_result";
/// Return oversized BIGNUM literals as decimal text.
pub const WIDE_INTEGER_AS_TEXT: &str = "wide_integer_as_text";
/// Greatest integral magnitude in BigQuery’s signed 256-bit fixed-point type.
pub const BIGNUMERIC_LIMIT: &str = "578960446186580977117854925043439539266";
/// Return a TIMETZ result as text instead of a time with an offset.
pub const TIME_WITH_OFFSET_AS_TEXT: &str = "time_with_offset_as_text";
/// Statistics with engine-specific accumulation, including their list and array variants.
pub const STATISTICS: &[&str] = &[
    "corr",
    "covar_pop",
    "covar_samp",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "var_pop",
    "var_samp",
    "variance",
    "entropy",
    "favg",
    "fsum",
    "sumkahan",
    "kahan_sum",
    "geometric_mean",
    "geomean",
    "kurtosis",
    "kurtosis_pop",
    "product",
    "regr_intercept",
    "regr_r2",
    "regr_slope",
    "regr_sxx",
    "regr_sxy",
    "regr_syy",
    "sem",
    "skewness",
];
/// Why no rule converts a statistic.
pub const ACCUMULATION_ORDER_REASON: &str = "not yet translated: unpublished accumulation order. DuckDB accumulates this statistic in floating point in an order of its own, and BigQuery publishes no order for its counterpart, so no rule shows their last bits agree";
/// The functions DuckDB computes anew at each call, whose result a later select-list item cannot read by repeating the call.
pub const VOLATILE_FUNCTIONS: &[&str] = &[
    "random",
    "gen_random_uuid",
    "uuid",
    "uuidv4",
    "uuidv7",
    "nextval",
    "setseed",
];
/// The node kind of a literal.
pub const LITERAL_KIND: &str = "literal";
/// The key an `EXTRACT` part outside the standard ones is written under.
pub const CUSTOM_FIELD: &str = "Custom";
/// The word ending DuckDB interval text that negates the whole interval.
pub const AGO_WORD: &str = "ago";
/// The name of the fixture's ordering column.
pub const ORDINAL_NAME: &str = "ordinal";
/// How a guard's message starts when DuckDB raises an integer overflow, which BigQuery's kinds read as an overflow.
pub const INTEGER_OVERFLOW_ERROR: &str = "Integer Overflow";
/// A guard's message for text DuckDB rejects but BigQuery reads, worded as BigQuery's own rejection.
pub const DOUBLE_TEXT_ERROR: &str = "Bad double value";
/// The divergence of BigQuery raising on a FLOAT64 overflow or an argument outside a function's domain, where DuckDB returns an infinity or NaN.
pub const FLOAT_RAISE_DIVERGENCE: &str = "float_raise";
/// The divergence of BigQuery's CAST rejecting text DuckDB reads, such as `'1.5'` as an integer.
pub const TEXT_RAISE_DIVERGENCE: &str = "text_raise";
/// The divergence of a DuckDB date, time, timestamp or interval BigQuery holds no value for: infinity, a year outside 1 to 9999, 24:00:00, or an interval past BigQuery's limits.
pub const TEMPORAL_RANGE_DIVERGENCE: &str = "temporal_range_raise";
/// The divergence of a NaN or infinite amount given to `to_seconds` or `to_milliseconds`, where both engines raise but BigQuery's error is an invalid conversion and DuckDB's an out-of-range interval.
pub const NON_FINITE_INTERVAL_DIVERGENCE: &str = "non_finite_interval_raise";
/// The one part of a TIMESTAMPTZ DuckDB reads alike in every session time zone.
pub const EPOCH_PART: &str = "epoch";
/// The assumption that DuckDB's session time zone is UTC, as BigQuery's default: a conversion reading a TIMESTAMPTZ's local date, wall time or parts, or the local clock, relies on it.
pub const SESSION_ZONE_DIVERGENCE: &str = "duckdb_session_zone_utc";
/// The range guard's message where DuckDB's value lies outside BigQuery's range.
pub const TEMPORAL_RANGE_ERROR: &str = "BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years";
/// The rule writing dates, times, timestamps and intervals: their parts, arithmetic, clocks and the functions building intervals.
pub const TEMPORAL_RULE: &str = "duckdb.temporal";
/// The most months a BigQuery interval holds either way: 10,000 years.
pub const INTERVAL_MONTHS_LIMIT: i64 = 120_000;
/// The most days a BigQuery interval holds either way.
pub const INTERVAL_DAYS_LIMIT: i64 = 3_660_000;
/// The most microseconds a BigQuery interval holds either way: 87,840,000 hours.
pub const INTERVAL_MICROS_LIMIT: i64 = 316_224_000_000_000_000;
/// Microseconds in an hour.
pub const MICROS_PER_HOUR: i64 = 3_600_000_000;
/// Microseconds in a minute.
pub const MICROS_PER_MINUTE: i64 = 60_000_000;
/// Microseconds in a second.
pub const MICROS_PER_SECOND: i64 = 1_000_000;
/// The guard's message where a DuckDB nanosecond value has digits below a microsecond, which BigQuery cannot hold.
pub const NANOSECOND_ERROR: &str = "BigQuery holds no time finer than a microsecond, and this DuckDB nanosecond value has digits below one";
/// DuckDB's word for an infinite date or timestamp, in any case and after an optional minus.
pub const INFINITY_TEXT: &str = "infinity";
/// The last year BigQuery's dates and timestamps hold.
pub const MAX_YEAR: i32 = 9999;
/// The digits after the point BigQuery's times and timestamps hold, microseconds.
pub const MAX_FRACTION_DIGITS: usize = 6;
/// The digits of a year in date text.
pub const YEAR_DIGITS: usize = 4;
/// The digits of an hour, minute or second field in clock text.
pub const CLOCK_FIELD_DIGITS: usize = 2;
/// Hours in a day.
pub const HOURS_PER_DAY: i64 = 24;
/// Minutes in an hour.
pub const MINUTES_PER_HOUR: i64 = 60;
/// Seconds in a minute.
pub const SECONDS_PER_MINUTE: i64 = 60;
/// The first hour an offset from UTC cannot reach.
pub const OFFSET_HOURS_LIMIT: i64 = 16;
/// DuckDB packs the reversed offset in the low 24 bits of a TIMETZ sort key.
pub const TIMETZ_OFFSET_BITS: u32 = 24;
/// February, the month after which a year's leap day falls.
pub const FEBRUARY: u32 = 2;
/// Microseconds in a millisecond.
pub const MICROS_PER_MILLISECOND: i64 = 1_000;
/// The digits after the point DuckDB's nanosecond types hold.
pub const NANOSECOND_DIGITS: usize = 9;
/// Microseconds in a day.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;
/// Widest DuckDB decimal a ClickHouse sum, rounding or product takes: one digit over an operand of a sum or difference. A wider one is read, compared and cast in Decimal128, where a computation could overflow differently from DuckDB's.
pub const CLICKHOUSE_DECIMAL_PRECISION: u8 = 19;
/// Widest ClickHouse decimal operand: products stay within this precision as well.
pub const CLICKHOUSE_DECIMAL_OPERAND_PRECISION: u8 = 18;
/// Query settings a ClickHouse join needs: unmatched outer-join columns read NULL, not a default.
pub const CLICKHOUSE_JOIN_SETTINGS: &str = " SETTINGS join_use_nulls = 1";
/// DuckDB table functions, besides its `duckdb_`, `pragma_`, `parquet_` and `read_` families, that read DuckDB's own catalog, settings, logs, files or SQL text.
pub const DUCKDB_STATE_FUNCTIONS: &[&str] = &[
    "check_peg_parser",
    "checkpoint",
    "disable_logging",
    "enable_logging",
    "force_checkpoint",
    "glob",
    "icu_calendar_names",
    "json_execute_serialized_sql",
    "pg_timezone_names",
    "query",
    "query_table",
    "sniff_csv",
    "sql_tokenize",
    "truncate_duckdb_logs",
    "which_secret",
];
/// Why the ClickHouse writer refuses those table functions.
pub const DUCKDB_STATE_REASON: &str = "the table function reads DuckDB's own catalog, settings, logs, files or SQL text, which have no ClickHouse counterpart";
/// The most rows the ClickHouse writer spells out for a constant range, generate_series or unnest.
pub const CLICKHOUSE_SERIES_LIMIT: usize = 1_000;
/// The function the writer parses VARCHAR as DOUBLE with, used nowhere else, so a statement that holds it is known to need precise parsing.
pub const CLICKHOUSE_TEXT_DOUBLE: &str = "toFloat64OrNull(";
/// How the ClickHouse writer opens a GROUP BY of written-out grouping sets, used nowhere else, so a statement that holds it is known to group by sets.
pub const CLICKHOUSE_GROUPING_SETS: &str = " GROUP BY GROUPING SETS (";
/// The call the writer reads grouping bits with, used nowhere else.
pub const CLICKHOUSE_GROUPING_CALL: &str = "toInt64(grouping(";
/// A HAVING condition no group fails that makes ClickHouse aggregate, without which it drops the empty grouping set's row from a SELECT holding no aggregate.
pub const CLICKHOUSE_TOTALS_HAVING: &str = "count() >= 0";
/// The settings under which ClickHouse reads a key its grouping set leaves out as NULL and sets a grouping bit where the key is left out, as DuckDB does.
pub const CLICKHOUSE_GROUPING_SETTINGS: &str =
    "group_by_use_nulls = 1, force_grouping_standard_compatibility = 1";
/// The setting under which ClickHouse parses text as the nearest DOUBLE; its default parser can land an ulp away even for `1.68`.
pub const CLICKHOUSE_PRECISE_FLOATS: &str = "precise_float_parsing = 1";
/// The engine of a table an effect case creates: Memory applies an `ALTER TABLE` mutation before the statement returns.
pub const CLICKHOUSE_TABLE_ENGINE: &str = "ENGINE = Memory";
/// The ClickHouse type an INTERVAL input column is stored as: DuckDB's months, days and microseconds kept apart.
pub const CLICKHOUSE_INTERVAL_TUPLE: &str =
    "Tuple(months Nullable(Int64), days Nullable(Int64), micros Nullable(Int64))";
/// The first day ClickHouse's Date32 and DateTime64 hold, 1900-01-01, in days after 1970-01-01.
pub const CLICKHOUSE_FIRST_DAY: i64 = -25_567;
/// The last day ClickHouse's Date32 and DateTime64 hold, 2299-12-31, in days after 1970-01-01.
pub const CLICKHOUSE_LAST_DAY: i64 = 120_529;
/// The seconds DuckDB counts in an interval's year when it reads the epoch: 365.25 days.
pub const SECONDS_PER_YEAR: i64 = 31_557_600;
/// The seconds DuckDB counts in an interval's month when it reads the epoch: 30 days.
pub const SECONDS_PER_MONTH: i64 = 2_592_000;
/// The seconds in a day.
pub const SECONDS_PER_DAY: i64 = 86_400;
/// The Julian day number of 1970-01-01, which DuckDB's julian adds to a date's day count.
pub const JULIAN_DAY_OF_UNIX_EPOCH: i64 = 2_440_588;
/// The hexadecimal digits of the site id in a reader raise's message, `<tag>#<id>: <message>`.
pub const RAISE_ID_DIGITS: usize = 12;
/// The error a converted list function raises on a NULL input, for which DuckDB returns a NULL list and ClickHouse has no NULL array.
pub const CLICKHOUSE_NULL_LIST_ERROR: &str =
    "DuckDB returns a NULL list for this NULL input, and ClickHouse has no NULL array";
/// The error json_keys raises on ClickHouse where DuckDB returns a NULL list for a document without the path.
pub const CLICKHOUSE_NULL_KEYS_ERROR: &str = "DuckDB returns a NULL list for a JSON document without this path, and ClickHouse has no NULL array";
/// The year DuckDB's time_bucket counts month widths from, its default origin 2000-01-01.
pub const BUCKET_ORIGIN_YEAR: i64 = 2_000;
/// The day DuckDB's time_bucket counts day and time widths from, Monday 2000-01-03, in days after 1970-01-01.
pub const BUCKET_ORIGIN_DAY: i64 = 10_959;
/// The nanoseconds in a microsecond, which DuckDB's epoch_ns multiplies a timestamp's microseconds by.
pub const NANOS_PER_MICRO: i64 = 1_000;
/// One more than the digits a JSON path index may have.
pub const JSON_INDEX_DIGITS: usize = 10;
/// The statement API saturates Databricks day-time intervals outside signed nanoseconds.
pub const MAX_INTERVAL_MICROS: i64 = i64::MAX / 1_000;
/// The days DuckDB counts in a month where it carries days into months.
pub const DAYS_PER_MONTH: i64 = 30;
/// The divergence of BigQuery raising beyond INT64 where a HUGEINT or UBIGINT holds the value.
pub const INT64_RAISE_DIVERGENCE: &str = "int64_raise";
/// The divergence of a DECIMAL sum past NUMERIC's 29 digits before the point, which DuckDB's DECIMAL(38, s) holds and BigQuery raises on.
pub const NUMERIC_RANGE_DIVERGENCE: &str = "numeric_range_raise";
/// The divergence of BigQuery's REPEAT, LPAD and RPAD raising past 1 MB of output, where DuckDB returns up to 4 GB.
pub const SIZE_RAISE_DIVERGENCE: &str = "size_raise";
/// The code points below which JSON text escapes a character as `\uXXXX`.
pub const JSON_CONTROL_LIMIT: u32 = 0x20;
/// The hexadecimal digits of one byte.
pub const BYTE_HEX_DIGITS: i64 = 2;
/// The decimal precision needed for every unsigned byte.
pub const BYTE_DECIMAL_DIGITS: u8 = 3;
/// The maximum width of the day count between two four-digit calendar dates.
pub const DATE_DISTANCE_DIGITS: u8 = 7;
/// The decimal precision needed for every unsigned 64-bit integer.
pub const UINT64_DECIMAL_DIGITS: u8 = 20;
/// The hexadecimal digits of a UUID.
pub const UUID_HEX_DIGITS: usize = 32;
/// The divergence of text holding a character Unicode added after DuckDB 2.0's 15.1 tables, which BigQuery's normalization may compose, reorder, decompose or strip as a mark.
pub const UNICODE_NORMALIZATION_DIVERGENCE: &str = "unicode_normalization";
/// The guard's message where text holds such a character.
pub const UNICODE_NORMALIZATION_ERROR: &str =
    "DuckDB's Unicode tables predate a character of this text, which BigQuery normalizes";
/// The newest Unicode tables NORMALIZATION_ADDED covers; on newer unicode-normalization tables, non-ASCII text isn't normalized inline.
pub const NORMALIZATION_ADDED_THROUGH: (u8, u8, u8) = (18, 0, 0);
/// The Unicode tables of unicode-case-mapping whose mappings DuckDB 2.0's 15.1 tables share; on other tables, non-ASCII text isn't case-mapped inline.
pub const CASE_MAPPING_TABLES: (u64, u64, u64) = (15, 0, 0);
/// The characters Unicode 16, 17 and 18 added that NFC may compose, reorder or decompose, that start or end a composition, or that are marks: DuckDB 2.0 leaves each alone, where BigQuery's NFC or a strip of marks may not.
pub const NORMALIZATION_ADDED: &[(u32, u32)] = &[
    (0x05C8, 0x05C9),
    (0x0897, 0x0897),
    (0x0B53, 0x0B54),
    (0x1ACF, 0x1AF0),
    (0x105C9, 0x105C9),
    (0x105D2, 0x105D2),
    (0x105DA, 0x105DA),
    (0x105E4, 0x105E4),
    (0x10D69, 0x10D6D),
    (0x10ECB, 0x10ECF),
    (0x10EF0, 0x10EFC),
    (0x11382, 0x11385),
    (0x1138B, 0x1138B),
    (0x1138E, 0x1138E),
    (0x11390, 0x11391),
    (0x113B8, 0x113C0),
    (0x113C2, 0x113C2),
    (0x113C5, 0x113C5),
    (0x113C7, 0x113CA),
    (0x113CC, 0x113D0),
    (0x113D2, 0x113D2),
    (0x113E1, 0x113E2),
    (0x11B60, 0x11B67),
    (0x11DF0, 0x11DF0),
    (0x11F5A, 0x11F5A),
    (0x1611E, 0x1612F),
    (0x16D63, 0x16D63),
    (0x16D67, 0x16D6A),
    (0x1D127, 0x1D128),
    (0x1D250, 0x1D252),
    (0x1D25B, 0x1D25C),
    (0x1D25F, 0x1D25F),
    (0x1D280, 0x1D281),
    (0x1E5EE, 0x1E5EF),
    (0x1E6E3, 0x1E6E3),
    (0x1E6E6, 0x1E6E6),
    (0x1E6EE, 0x1E6EF),
    (0x1E6F5, 0x1E6F5),
];
/// The divergence of text holding a character that may join its neighbour in one grapheme cluster, which DuckDB's grapheme functions count as one and BigQuery's as several.
pub const GRAPHEME_RAISE_DIVERGENCE: &str = "grapheme_raise";
/// The guard's message where text holds a character that may join a grapheme cluster.
pub const GRAPHEME_ERROR: &str =
    "DuckDB counts this text by grapheme clusters, which join characters BigQuery counts apart";
/// An RE2 pattern for a character that may join its neighbour in a grapheme cluster, as DuckDB's grapheme functions and reverse read them: a mark, a format character such as a joiner, a code point RE2 knows no category of, a conjoining Hangul jamo, a regional indicator, an emoji modifier, a halfwidth sound mark, a spacing mark or prepended letter, and every character of the historic Brahmic scripts from U+11000, which hold the remaining prepended letters. A carriage return and line feed stay two in DuckDB.
pub const GRAPHEME_JOINER_PATTERN: &str = r"[^\p{L}\p{N}\p{P}\p{S}\p{Z}\p{Cc}\p{Co}]|[\x{1100}-\x{11FF}\x{A960}-\x{A97F}\x{D7B0}-\x{D7FF}\x{1F1E6}-\x{1F1FF}\x{1F3FB}-\x{1F3FF}\x{FF9E}\x{FF9F}\x{E33}\x{EB3}\x{D4E}\x{11000}-\x{11FFF}]";
/// The most digits a DECIMAL may hold for median to average it exactly, as DuckDB does in doubles.
pub const MEDIAN_DIGITS: u8 = 15;
/// The most digits of a DECIMAL DuckDB holds in a BIGINT, whose median it interpolates in doubles over the unscaled integers.
pub const MEDIAN_BIGINT_DIGITS: u8 = 18;
/// DuckDB's quantile over a reservoir sample of its input.
pub const RESERVOIR_FUNCTION: &str = "reservoir_quantile";
/// How many values reservoir_quantile keeps when given no sample size.
pub const RESERVOIR_SIZE: i128 = 8192;
/// The largest denominator of a quantile reservoir_quantile converts: DuckDB reads a decimal of at most 15 digits as a double by one exact division, the double BigQuery reads from its text.
pub const RESERVOIR_DENOMINATOR: i128 = 1_000_000_000_000_000;
/// The divergence of reservoir_quantile raising where a group holds more values than its reservoir, which DuckDB samples at random.
pub const RESERVOIR_DIVERGENCE: &str = "reservoir_raise";
/// The start of the guard's message where a group outgrows reservoir_quantile's reservoir.
pub const RESERVOIR_ERROR: &str =
    "DuckDB's reservoir_quantile samples at random past its reservoir";
/// The guard's message where a DOUBLE sum or average over a group's rows is not exact in every order of addition.
pub const SUM_ORDER_ERROR: &str = "float_sum_order: BigQuery sums these DOUBLE values as DuckDB does only where each is a whole multiple of 2^-16 and their absolute sum stays below 2^37";
/// The guard's message where an integer or DECIMAL average over a group's rows might round twice in DuckDB.
pub const AVERAGE_ERROR: &str = "average_rounding_raise: BigQuery averages as DuckDB does only for fewer than 2,048 integers and a sum, scaled to a whole number for a DECIMAL, below 2^53";
/// The most decimal places of a DECIMAL whose average converts.
pub const AVERAGE_MAX_SCALE: u8 = 4;
/// The most digits of a DECIMAL whose decimal_average converts: DuckDB's 128-bit sum of such values never overflows, nor does BigQuery's BIGNUMERIC sum.
pub const DECIMAL_AVERAGE_DIGITS: u8 = 18;
/// The most decimal places of a DECIMAL whose decimal_average converts, as many as BigQuery's NUMERIC holds.
pub const DECIMAL_AVERAGE_SCALE: u8 = 9;
/// The divergence of first, last and any_value without an ORDER BY returning the value of one of the group's rows, which DuckDB and BigQuery may choose differently.
pub const ROW_CHOICE_DIVERGENCE: &str = "row_choice";
/// DuckDB's aggregate taking the last row's value, whose ORDER BY the conversion writes in reverse to take the first.
pub const LAST_FUNCTION: &str = "last";
/// The divergence of arg_max and arg_min raising where rows of several values tie on the value that decides the result.
pub const ARG_TIES_DIVERGENCE: &str = "arg_max_ties";
/// Unordered MODE can choose any of several distinct, equally frequent values.
pub const MODE_TIES_DIVERGENCE: &str = "mode_ties";
/// The divergence of `signbit` of a NaN, whose sign DuckDB reads and BigQuery cannot.
pub const NAN_SIGN_DIVERGENCE: &str = "nan_sign_raise";
/// The guard's message where `signbit` reads a NaN.
pub const NAN_SIGN_ERROR: &str = "DuckDB reads the sign bit of a NaN, which BigQuery cannot read";
/// The divergence of `regexp_full_match` raising for a column pattern that opens a `\\Q` quote it never closes or ends in a lone backslash.
pub const PATTERN_QUOTE_DIVERGENCE: &str = "pattern_quote_raise";
/// The divergence of `min` or `max` over DOUBLE values reaching a zero both signs of which are among them, where DuckDB returns either.
pub const ZERO_SIGN_DIVERGENCE: &str = "zero_sign_ties";
/// The guard's message where `min` or `max` reaches a zero both signs of which are among the values.
pub const ZERO_SIGN_ERROR: &str = "DuckDB returns either signed zero where min or max reaches a zero the values hold with both signs";
/// The guard's message where a DOUBLE median's middle values are zeros and the values hold zeros of both signs.
pub const MEDIAN_ZERO_SIGN_ERROR: &str = "DuckDB returns either signed zero where the median reaches a zero the values hold with both signs";
/// The guard's message where a DOUBLE quantile picks a zero and the values hold zeros of both signs.
pub const QUANTILE_ZERO_SIGN_ERROR: &str = "DuckDB returns either signed zero where a quantile picks a zero the values hold with both signs";
/// The guard's message where a DOUBLE median reads a value whose half may round, which a fused multiply-add rounds otherwise.
pub const MEDIAN_HALF_ERROR: &str = "float_sum_order: BigQuery takes the median of these DOUBLE values as DuckDB does only where none lies between zero and 2^-1021, whose halves may round";
/// The guard's message where list_mad reads a DOUBLE or a distance whose half may round, which a fused multiply-add rounds otherwise.
pub const MAD_HALF_ERROR: &str = "float_sum_order: BigQuery takes the median distance of these DOUBLE values as DuckDB does only where no value or distance lies between zero and 2^-1021, whose halves may round";
/// 2^-1021, twice the least normal DOUBLE: half of any DOUBLE at least this far from zero is exact.
pub const EXACT_HALF_LIMIT: &str = "4.450147717014403e-308";
/// The guard's message where rows of several values tie on the value deciding arg_max or arg_min.
pub const ARG_TIES_ERROR: &str = "DuckDB returns the value of any one of the rows tying on the value deciding arg_max or arg_min, and these rows hold several values";
/// The characters of one base64 group, and the most `=` that may pad the last.
pub const BASE64_GROUP: usize = 4;
pub const BASE64_MAX_PADDING: usize = 2;
/// A guard's message where DuckDB's from_base64 rejects text BigQuery decodes, worded as DuckDB's own error.
pub const BASE64_ERROR: &str = "Conversion Error: Could not decode string as base64";
/// The function whose `position(needle IN text)` spelling converts to STRPOS.
pub const POSITION_FUNCTION: &str = "position";
/// The keyword of position's `needle IN text` spelling.
pub const POSITION_IN: &str = "IN";
/// The arguments of `position(needle IN text)`: the needle and the text.
pub const POSITION_ARGUMENTS: usize = 2;
/// The kind of an ILIKE pattern match.
pub const ILIKE_KIND: &str = "i_like";
/// The function that keeps the first characters, where `right` keeps the last.
pub const LEFT_FUNCTION: &str = "left";
/// DuckDB's path function that also takes whether to trim the extension.
pub const PARSE_FILENAME_FUNCTION: &str = "parse_filename";
/// The most bytes BigQuery's REPEAT, LPAD and RPAD return.
pub const BIGQUERY_OUTPUT_LIMIT: i128 = 1_048_576;
/// The most bytes a DuckDB string holds; repeat past it raises DuckDB's Out of Range error.
pub const DUCKDB_STRING_LIMIT: i128 = 4_294_967_295;
/// The largest offset or length DuckDB's substring, left and right take; past it they raise.
pub const SUBSTRING_HIGH: i128 = 4_294_967_295;
/// The smallest offset or length DuckDB's substring takes; below it, it raises.
pub const SUBSTRING_LOW: i128 = -4_294_967_296;
/// A guard's message where DuckDB's substring raises on its offset, worded as DuckDB's own error.
pub const SUBSTRING_OFFSET_ERROR: &str =
    "Out of Range Error: Substring offset outside of supported range";
/// A guard's message where DuckDB's substring or left raises on its length, worded as DuckDB's own error.
pub const SUBSTRING_LENGTH_ERROR: &str =
    "Out of Range Error: Substring length outside of supported range";
/// Why a MERGE that updates or deletes matched rows is refused when the case does not prove its source unique on the match key: DuckDB 2.0.1 applies every source row that matches a target row, one after another, where BigQuery and Databricks reject the second.
pub const MERGE_SOURCE_NOT_UNIQUE: &str = "a MERGE whose source may match a target row more than once, which DuckDB applies once per match and the target rejects; the case must insert distinct integer keys into the source";
/// A guard's message where DuckDB's hamming raises on strings of different byte lengths, worded as DuckDB's own error.
pub const HAMMING_LENGTH_ERROR: &str =
    "Invalid Input Error: Mismatch Function: Strings must be of equal length!";
/// A guard's message where DuckDB's hamming raises on two empty strings, worded as DuckDB's own error.
pub const HAMMING_EMPTY_ERROR: &str =
    "Invalid Input Error: Mismatch Function: Strings must be of length > 0!";
/// A guard's message where DuckDB's jaccard raises on an empty string, worded as DuckDB's own error.
pub const JACCARD_EMPTY_ERROR: &str =
    "Invalid Input Error: Jaccard Function: An argument too short!";
/// The start of DuckDB's error where url_decode decodes bytes that are no UTF-8, followed by the text.
pub const URL_DECODE_ERROR: &str = "Invalid Input Error: Failed to decode string \"";
/// The end of DuckDB's error where url_decode decodes bytes that are no UTF-8.
pub const URL_DECODE_ERROR_END: &str = "\" using URL decoding - decoded value is invalid UTF8";
/// The node kind of `TRY_CAST`, which returns NULL where `CAST` raises.
pub const TRY_CAST_KIND: &str = "try_cast";
/// The most digits a DuckDB DECIMAL holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// The most exponent digits a DOUBLE spelling the ClickHouse writer casts may have.
pub const MAX_EXPONENT_DIGITS: usize = 3;
/// The length of a `YYYY-MM-DD` date's text.
pub const DATE_TEXT_LENGTH: usize = 10;
/// The length of a `hh:mm:ss` clock's text.
pub const CLOCK_TEXT_LENGTH: usize = 8;
/// The largest UTC offset, in hours, both engines read in a TIMESTAMPTZ's text.
pub const MAX_OFFSET_HOURS: u32 = 15;
/// The node kinds of the bitwise operators start with this.
pub const BITWISE_PREFIX: &str = "bitwise_";
/// The type name a cast to DuckDB's BIT carries.
pub const BIT_TYPE_NAME: &str = "bit";
/// The most bits a ClickHouse writer's BIT aggregate holds, one 64-bit word.
pub const MAX_BIT_WORD: usize = 64;
/// The operator that negates a case-insensitive regular-expression match.
pub const NOT_IMATCH_OPERATOR: &str = "!~*";
/// Minimum scale retained when Databricks reduces an over-wide decimal result.
pub const MIN_ADJUSTED_SCALE: u8 = 6;
/// The largest list bound or size the ClickHouse writer converts from a literal.
pub const LIST_LENGTH_LIMIT: i128 = 10_000;
/// Zero as a DOUBLE, which equals -0.
pub const DOUBLE_ZERO: f64 = 0.0;
/// One as a DOUBLE, the bound of the inverse sine, cosine and hyperbolic functions' domains.
pub const DOUBLE_ONE: f64 = 1.0;
/// Past 171.6, DuckDB's gamma overflows DOUBLE; ClickHouse's tgamma is compared only below this.
pub const GAMMA_LIMIT: f64 = 171.0;
/// 2^53: from here a DOUBLE skips integers, so ClickHouse's pow and DECIMAL reads can round to the other neighbour.
pub const EXACT_DOUBLE_LIMIT: f64 = 9_007_199_254_740_992.0;
/// Most digits after the point of a DECIMAL read as DOUBLE: 10^22 is the largest power of ten a DOUBLE holds exactly, so both engines divide exact operands once.
pub const EXACT_DOUBLE_SCALE: u8 = 22;
/// Why DuckDB math functions ClickHouse rounds differently stay refused.
pub const INEXACT_MATH: &str = "ClickHouse computes this function with its own math library, whose results differ from DuckDB's in the last digits for some inputs";
/// The fewest CASE or IF branches that may be zero whose zeros BigQuery can merge.
pub const MERGING_BRANCHES: usize = 2;
/// Why CASE and IF refuse DOUBLE or STRUCT branches that may be zeros of both signs.
pub const ZERO_SIGN_BRANCHES_REFUSAL: &str = "BigQuery may fold a CASE's or IF's branches to constants and returns the first branch's zero for every equal zero, merging 0.0 and -0.0; conversion refuses DOUBLE or STRUCT branches where two may be zero, unless both are constant zeros of one sign";
/// Why a set operation with a DOUBLE column, a list of DOUBLEs, or a STRUCT that may hold one, is refused.
pub const ZERO_SIGN_MERGE_REFUSAL: &str = "where each branch of a UNION ALL holds an equal constant in a column, BigQuery returns the first branch's constant in every row, merging equal values holding zeros of both signs, and it may fold any value this statement reads to a constant; conversion does not know a set operation's rows, so it refuses a DOUBLE column, a list of DOUBLEs, or a STRUCT that may hold one";
/// The fractional digits BigQuery's NUMERIC holds.
pub const NUMERIC_SCALE: u8 = 9;
/// The most digits of a DECIMAL DuckDB stores in 64 bits, where it keeps a product of two such DECIMALs and raises past them.
pub const INT64_DECIMAL_WIDTH: u8 = 18;
/// How DuckDB's error starts where a DECIMAL product kept in 18 digits overflows them.
pub const DECIMAL_PRODUCT_OVERFLOW_ERROR: &str =
    "Out of Range Error: Overflow in multiplication of DECIMAL(18)";
/// The integer digits BigQuery's NUMERIC holds.
pub const NUMERIC_INTEGER_DIGITS: u8 = 29;
/// The magnitude below which a DOUBLE rounds to an integer an i128 holds, so a cast of it folds.
pub const INTEGER_CAST_LIMIT: f64 = 1e19;
/// The most digits of integer text a cast folds; longer text is past every integer type.
pub const MAX_INTEGER_TEXT_DIGITS: usize = 30;
/// GoogleSQL's reserved keywords, which an identifier quotes.
pub const RESERVED_WORDS: &[&str] = &[
    "ALL",
    "AND",
    "ANY",
    "ARRAY",
    "AS",
    "ASC",
    "ASSERT_ROWS_MODIFIED",
    "AT",
    "BETWEEN",
    "BY",
    "CASE",
    "CAST",
    "COLLATE",
    "CONTAINS",
    "CREATE",
    "CROSS",
    "CUBE",
    "CURRENT",
    "DEFAULT",
    "DEFINE",
    "DESC",
    "DISTINCT",
    "ELSE",
    "END",
    "ENUM",
    "ESCAPE",
    "EXCEPT",
    "EXCLUDE",
    "EXISTS",
    "EXTRACT",
    "FALSE",
    "FETCH",
    "FOLLOWING",
    "FOR",
    "FROM",
    "FULL",
    "GROUP",
    "GROUPING",
    "GROUPS",
    "HASH",
    "HAVING",
    "IF",
    "IGNORE",
    "IN",
    "INNER",
    "INTERSECT",
    "INTERVAL",
    "INTO",
    "IS",
    "JOIN",
    "LATERAL",
    "LEFT",
    "LIKE",
    "LIMIT",
    "LOOKUP",
    "MERGE",
    "NATURAL",
    "NEW",
    "NO",
    "NOT",
    "NULL",
    "NULLS",
    "OF",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "OVER",
    "PARTITION",
    "PRECEDING",
    "PROTO",
    "QUALIFY",
    "RANGE",
    "RECURSIVE",
    "RESPECT",
    "RIGHT",
    "ROLLUP",
    "ROWS",
    "SELECT",
    "SET",
    "SOME",
    "STRUCT",
    "TABLESAMPLE",
    "THEN",
    "TO",
    "TREAT",
    "TRUE",
    "UNBOUNDED",
    "UNION",
    "UNNEST",
    "USING",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
    "WITHIN",
];
/// DuckDB's error where `to_base` reads a negative number, which the converted SQL raises as DuckDB words it.
pub const TO_BASE_NUMBER_ERROR: &str =
    "Invalid Input Error: 'to_base' number must be greater than or equal to 0";
/// DuckDB's error where `to_base` reads a radix outside 2 to 36.
pub const TO_BASE_RADIX_ERROR: &str =
    "Invalid Input Error: 'to_base' radix must be between 2 and 36";
/// DuckDB's error where `to_base` reads a minimum length outside 0 to 64.
pub const TO_BASE_LENGTH_ERROR: &str =
    "Invalid Input Error: 'to_base' min_length must be between 0 and 64";
/// The radixes and minimum lengths `to_base` reads.
pub const TO_BASE_RADIXES: (i128, i128) = (2, 36);
pub const TO_BASE_LENGTHS: (i128, i128) = (0, 64);
/// The digits `to_base` writes, in order of their value.
pub const BASE_DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// DuckDB's error where `unbin` reads a character other than 0 or 1, without the character it names.
pub const BINARY_DIGIT_ERROR: &str = "Invalid Input Error: Invalid input for binary digit";
/// The byte-size units `format_bytes` writes past bytes, each 1024 times the one before.
pub const BINARY_UNITS: (i128, &[&str]) = (1024, &["KiB", "MiB", "GiB", "TiB", "PiB"]);
/// The byte-size units `formatReadableDecimalSize` writes past bytes, each 1000 times the one before.
pub const DECIMAL_UNITS: (i128, &[&str]) = (1000, &["kB", "MB", "GB", "TB", "PB"]);
/// The widest field printf or format converts; a wider one would test the engines' memory limits, not their formatting.
pub const MAX_FORMAT_WIDTH: usize = 10_000;
/// Why printf and format refuse to write a DOUBLE: BigQuery's FORMAT rounds some differently.
pub const DOUBLE_FORMAT_REASON: &str = "BigQuery's FORMAT rounds some doubles differently from DuckDB, such as 0.35 to one digit as 0.4 where DuckDB writes 0.3";
/// The divergence of a time zone name known only when the query runs that BigQuery reads only as UTC or `Area/Place`, where DuckDB also reads POSIX names, other spellings of a name's case and abbreviations.
pub const ZONE_NAME_DIVERGENCE: &str = "zone_name_raise";
/// The time zone names both engines read alike: UTC and a region's names from the time zone database, `Area/Place`.
pub const ZONE_NAME_TEXT: &str = "UTC|[A-Z][a-z]+(/[A-Z][A-Za-z_]+)+";
/// The guard's message for a time zone name outside `ZONE_NAME_TEXT`, read by BigQuery's kinds as a rejected time zone.
pub const ZONE_NAME_ERROR: &str = "Invalid time zone: BigQuery reads only UTC and Area/Place names as DuckDB does, and DuckDB may read this one otherwise";
/// The Area/Place name DuckDB reads as UTC for an unknown zone, which the time zone database forbids and BigQuery does not read.
pub const UNKNOWN_ZONE: &str = "Etc/Unknown";
/// UTC, the zone both engines read alike and the session's zone.
pub const UTC_ZONE: &str = "UTC";
/// Hours past a wall time at which its zone's offset is read to find the later instant of a repeated time: the time zone database's longest repeat is 24 hours.
pub const REPEAT_LOOKAHEAD_HOURS: i64 = 25;
/// The latest instant the lookahead starts from, so adding it stays within BigQuery's range.
pub const LAST_LOOKAHEAD: &str = "9999-12-30 00:00:00+00";
/// The guard's message for seconds DuckDB's builders reject, read by BigQuery's kinds as an overflow, as DuckDB's is.
pub const SECONDS_RANGE_ERROR: &str =
    "Out of Range Error: DuckDB holds no time with seconds outside 0 to 60";
/// DuckDB's error for a bucket width of no months that is not positive, or of negative months.
pub const BUCKET_PERIOD_ERROR: &str = "Not implemented Error: Period must be greater than 0";
/// DuckDB's error for a TIMESTAMPTZ bucket width mixing days with time.
pub const BUCKET_DAYS_ERROR: &str =
    "Not implemented Error: Day intervals cannot have time component";
/// DuckDB's error for a bucket width mixing months with days or time.
pub const BUCKET_MONTHS_ERROR: &str =
    "Not implemented Error: Month intervals cannot have day or time component";
/// The guard's message for a time of day DuckDB's make_time rejects, past 24:00:00 or with a field out of range, read as an overflow, as DuckDB's is.
pub const TIME_RANGE_ERROR: &str = "Out of Range Error: DuckDB holds no time of day past 24:00:00 or with an hour or minute out of range";
/// The guard's message for date or time text that fits a format's fields but no calendar day, read as an overflow, as DuckDB's is.
pub const PARSE_RANGE_ERROR: &str = "Out of Range Error: DuckDB reads no date or time in this text, whose fields fit the format but no calendar day";
/// The guard's message for text that does not fit the format, as BigQuery words its own rejection.
pub const PARSE_REJECTED_ERROR: &str =
    "Failed to parse input string: the text does not fit the format";
/// The guard's message for text a format's fields read only loosely, such as a one-digit month, which BigQuery may read otherwise.
pub const PARSE_LOOSE_ERROR: &str = "Invalid datetime string: DuckDB reads this text loosely against the format, which no rule reads alike";
/// DuckDB's strptime that returns NULL, not an error, for text that fits no format.
pub const TRY_STRPTIME_FUNCTION: &str = "try_strptime";
/// The strftime flag that drops a field's leading zeros, as in `%-d`.
pub const STRFTIME_NO_PAD: &str = "-";
/// The months of a year.
pub const MONTHS_PER_YEAR: i64 = 12;
/// The months from March to December, which a year counted from March puts before January.
pub const MARCH_TO_DECEMBER: i64 = 10;
/// The BigQuery dataset an effect case's tables are made in, standing in for DuckDB's default schema.
pub const DEFAULT_DATASET: &str = "main";
/// The name DuckDB gives the in-memory database an effect case runs in.
pub const DEFAULT_CATALOG: &str = "memory";
/// The rule writing an effect case's DDL and DML over the scratch datasets.
pub const EFFECT_RULE: &str = "duckdb.effect";
/// The divergence of `UPDATE ... FROM` where a target row matches several source rows: DuckDB writes one of them, BigQuery raises.
pub const UPDATE_MATCH_DIVERGENCE: &str = "update_match_raise";
/// The divergence an unordered JSON group relies on: DuckDB writes the values in the order rows arrive.
pub const ROW_ORDER_DIVERGENCE: &str = "row_order_raise";
/// DuckDB's error for a NULL key of json_object.
pub const JSON_NULL_KEY_ERROR: &str = "Invalid Input Error: JSON key cannot be NULL";
/// DuckDB's error for a NULL key of json_group_object.
pub const JSON_GROUP_NULL_KEY_ERROR: &str =
    "Invalid Input Error: json_group_object key cannot be NULL";
/// A guard's message where an unordered JSON group holds values that differ, whose order DuckDB takes from the order rows arrive.
pub const ROW_ORDER_ERROR: &str = "DuckDB writes a group's values in the order rows arrive, and these rows hold values that differ";
/// Why a prepared statement or its parameters are refused.
pub const PARAMETER_REFUSAL: &str = "BigQuery binds a query parameter through the request that runs the query, which a conversion of SQL text cannot carry";
/// The `literal_type` of a quoted string literal in the parsed tree.
pub const STRING_LITERAL_TYPE: &str = "string";
/// DuckDB's integer division operator.
pub const INTEGER_DIVISION_OPERATOR: &str = "//";
/// The function `TRY(expr)`, which turns the errors of `expr` into NULL.
pub const TRY_FUNCTION: &str = "try";
/// The function reading a session variable set by `SET VARIABLE`.
pub const GETVARIABLE_FUNCTION: &str = "getvariable";
/// The tree node of `COLUMNS(...)`.
pub const COLUMNS_KIND: &str = "columns";
/// The tree node of a column reference.
pub const COLUMN_KIND: &str = "column";
/// The tree node of an `UNPIVOT` in FROM.
pub const UNPIVOT_KIND: &str = "unpivot";
/// The scale DuckDB computes integer bin boundaries at, so that truncation does not move them.
pub const BIN_SCALE: i128 = 1000;
/// The most bins `equi_width_bins` takes.
pub const MAX_BINS: i128 = 1_000_000;
/// Why `TRY_CAST` or `try_strptime` of text is refused unless the query writes text both engines read alike: no BigQuery form returns NULL exactly where DuckDB does.
pub const TRY_TEXT_REFUSAL: &str = "DuckDB's TRY_CAST and try_strptime read text by rules BigQuery cannot reproduce, such as '1_000', '0b101', '1e10' or ' 2024-1-2 ', and return NULL for text they cannot read or that falls outside the type; no rule returns a value or NULL exactly where DuckDB does, so only text written in the query that both engines read alike converts";
/// Why `TRY_CAST` of a date or time BigQuery cannot hold is refused: the conversion would raise where DuckDB's TRY_CAST returns the value.
pub const TRY_RANGE_REFUSAL: &str = "DuckDB's TRY_CAST returns this date or time, such as infinity, a year before 1 or 24:00:00, which BigQuery cannot hold; the converted cast would raise, so no rule converts it";
/// Why `TRY_CAST` of a JSON value to a number is refused: no rule reads a JSON string, boolean, array or object as DuckDB's TRY_CAST does.
pub const TRY_JSON_NUMBER_REFUSAL: &str = "DuckDB's TRY_CAST of a JSON value to a number returns NULL for a value it cannot read, where the converted read raises on a string, boolean, array or object and on a real past the DECIMAL's range; no rule returns NULL exactly where DuckDB does";
/// Why `TRY_CAST` of a DECIMAL wider than BIGINT to a HUGEINT or UBIGINT is refused: BigQuery's INT64 holds less than the target.
pub const TRY_WIDE_DECIMAL_REFUSAL: &str = "DuckDB's TRY_CAST holds a DECIMAL past BIGINT's range in a HUGEINT or UBIGINT, which BigQuery's INT64 cannot hold; SAFE_CAST would return NULL where DuckDB returns the value";
/// The first and last years every instant of which DuckDB's TIMESTAMP_NS holds; its range runs from 1677-09-21 00:12:43.145225 to 2262-04-11 23:47:16.854775.
pub const NANOSECOND_YEARS: (u16, u16) = (1678, 2261);
/// Why `TRY_CAST` to a nanosecond timestamp is refused for a value not known to lie in DuckDB's nanosecond range.
pub const TRY_NANOSECOND_REFUSAL: &str = "DuckDB's TRY_CAST to TIMESTAMP_NS or TIMESTAMPTZ_NS returns NULL for an instant outside 1677-09-21 to 2262-04-11, which BigQuery's timestamps hold; only a value written in the query between 1678 and 2261 converts";
/// The rule converting a DuckDB function no BigQuery SQL computes alike to a call of a temporary JavaScript function.
pub const JAVASCRIPT_RULE: &str = "duckdb.javascript";
/// The rounding difference between DuckDB's system math library and the gamma helper.
pub const GAMMA_DIVERGENCE: &str = "gamma_rounding";
/// Each BigQuery temporary JavaScript function conversion may define, by name, with the statement defining it. Integers stay BigInt end to end, and text is compared by code point, as DuckDB 2.0.1 compares it. A failure throws DuckDB's own message, which BigQuery reports after `Error: `.
pub const JAVASCRIPT_HELPERS: &[(&str, &str)] = &[
    ("sqlbabel_json_members", JSON_MEMBERS_HELPER),
    ("sqlbabel_json_pair", JSON_PAIR_HELPER),
    ("sqlbabel_json_structure", JSON_STRUCTURE_HELPER),
    ("sqlbabel_json_normalize", JSON_NORMALIZE_HELPER),
    ("sqlbabel_json_each", JSON_EACH_HELPER),
    ("sqlbabel_json_tree", JSON_TREE_HELPER),
    ("sqlbabel_json_transform", JSON_TRANSFORM_HELPER),
    ("sqlbabel_binom", BINOM_HELPER),
    ("sqlbabel_float32", FLOAT32_HELPER),
    ("sqlbabel_fixed", FIXED_HELPER),
    ("sqlbabel_remainder", REMAINDER_HELPER),
    ("sqlbabel_gcd", GCD_HELPER),
    ("sqlbabel_lcm", LCM_HELPER),
    ("sqlbabel_damerau_levenshtein", DAMERAU_LEVENSHTEIN_HELPER),
    ("sqlbabel_jaro_similarity", JARO_HELPER),
    ("sqlbabel_jaro_winkler_similarity", JARO_WINKLER_HELPER),
    ("sqlbabel_nextafter", NEXTAFTER_HELPER),
    ("sqlbabel_statistic", STATISTIC_HELPER),
    ("sqlbabel_list_statistic", LIST_STATISTIC_HELPER),
    ("sqlbabel_reduce_add", REDUCE_ADD_HELPER),
    ("sqlbabel_entropy", ENTROPY_HELPER),
    ("sqlbabel_mode", MODE_HELPER),
    (GAMMA_NAME, GAMMA_HELPER),
];
/// Only ties at the final maximum matter. A later observation can break an earlier tie.
const MODE_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_mode(xs ARRAY<STRING>) RETURNS STRING LANGUAGE js AS r"""
if (!xs || !xs.length) return null;
const counts = new Map();
let winner = null, best = 0;
for (const x of xs) {
  const count = (counts.get(x) || 0) + 1;
  counts.set(x, count);
  if (count > best) {
    best = count;
    winner = x;
  } else if (count === best) {
    winner = null;
  }
}
if (winner === null) throw new Error('mode_ties: several values tie for most frequent');
return winner;
""""#;
/// Two INTEGERs add exactly as doubles. Check the narrower range before the next step.
const REDUCE_ADD_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_reduce_add(xs ARRAY<FLOAT64>, seed FLOAT64, integral BOOL) RETURNS FLOAT64 LANGUAGE js AS r"""
let total = seed;
for (const x of xs) {
  if (total === null || x === null) return null;
  total += x;
  if (integral && (total < -2147483648 || total > 2147483647)) throw new Error('Out of Range Error: Overflow in addition of INT32');
}
return total;
""""#;
/// Update in list order, keeping variance and higher moments separate because they round differently.
const LIST_STATISTIC_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_list_statistic(xs ARRAY<FLOAT64>, op STRING) RETURNS FLOAT64 LANGUAGE js AS r"""
"#,
    include_str!("math/fma.js"),
    r#"if (!xs || !xs.length) return null;
if (op === 'product') return xs.reduce((a, x) => a * x, 1);
const higher = op === 'skewness' || op === 'kurtosis' || op === 'kurtosis_pop';
if (higher && xs.length < (op === 'skewness' ? 3 : op === 'kurtosis' ? 4 : 2)) return null;
let n = 0, mean = 0, m2 = 0, m3 = 0, m4 = 0;
for (const x of xs) {
  const delta = x - mean, step = delta / (n + 1);
  mean += step;
  if (higher) {
    const term = delta * step * n, square = step * step;
    if (op !== 'skewness') m4 += fma(-4 * step, m3, fma(term * square, n * n - n + 1, 6 * square * m2));
    m3 += fma(term * step, n - 1, -3 * step * m2);
    m2 += term;
  } else {
    m2 += delta * (x - mean);
  }
  n++;
}
if (higher) {
  if (m2 <= 0) return null;
  if (op === 'skewness') {
    const skew = Math.sqrt(n * (n - 1)) / (n - 2) * (Math.sqrt(n) * (m3 / m2) / Math.sqrt(m2));
    if (!Number.isFinite(skew)) throw new Error('Skewness is out of range!');
    return skew;
  }
  const ratio = n * (m4 / m2) / m2;
  const kurt = op === 'kurtosis_pop' ? ratio - 3 : (n - 1) * fma(n + 1, ratio, -3 * (n - 1)) / ((n - 2) * (n - 3));
  if (!Number.isFinite(kurt)) throw new Error('Kurtosis is out of range!');
  return kurt;
}
const divisor = op.endsWith('_samp') ? n - 1 : n;
if (!divisor) return null;
if (n === 1 && op !== 'sem') return 0;
const variance = m2 / divisor;
if (op === 'sem') return Math.sqrt(variance) / Math.sqrt(n);
return op.startsWith('var_') ? variance : Math.sqrt(variance);
""""#
);
/// Center before taking powers so a large common offset does not dominate the moments.
const STATISTIC_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_statistic(xs ARRAY<FLOAT64>, op STRING, q FLOAT64) RETURNS FLOAT64 LANGUAGE js AS r"""
if (!xs || !xs.length) return null;
const n = xs.length;
if (op === 'product') return xs.reduce((a, b) => a * b, 1);
if (op === 'mad' || op === 'quantile_cont') {
  function quantile(values) {
    values.sort((a, b) => a - b);
    const rank = q * (n - 1), i = Math.floor(rank);
    return rank === i ? values[i] : values[i] + (values[i+1] - values[i]) * (rank - i);
  }
  const center = quantile(xs);
  return op === 'mad' ? quantile(xs.map(x => Math.abs(x - center))) : center;
}
if (n < (op === 'kurtosis' ? 4 : op === 'skewness' ? 3 : 2)) return null;
const mean = xs.reduce((sum, x) => sum + x, 0) / n;
let second = 0, third = 0, fourth = 0;
for (const x of xs) {
  const d = x - mean, square = d * d;
  second += square;
  third += square * d;
  fourth += square * square;
}
if (second === 0) return null;
if (op === 'skewness') return n * Math.sqrt(n - 1) * third / ((n - 2) * Math.pow(second, 1.5));
const excess = n * fourth / (second * second) - 3;
return op === 'kurtosis_pop' ? excess : (n - 1) * ((n + 1) * excess + 6) / ((n - 2) * (n - 3));
""""#;
/// Count integer keys as text so neighbouring BIGINT values stay distinct in JavaScript.
const ENTROPY_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_entropy(xs ARRAY<STRING>) RETURNS FLOAT64 LANGUAGE js AS r"""
if (!xs || !xs.length) return 0;
const counts = new Map();
for (const x of xs) counts.set(x, (counts.get(x) || 0) + 1);
let bits = 0;
for (const count of counts.values()) {
  const p = count / xs.length;
  bits -= p * Math.log2(p);
}
return bits;
""""#;
/// With z in [-1/2, 1/2], evaluate 1/Gamma(1+z) in fixed point and use the recurrence to reach x. The descending coefficients are round(2^160 c_n), c_0 = 1 and n c_n = sum(k g_k c_(n-k), k=1..n), where g_1 is Euler's constant and g_k = (-1)^(k+1) zeta(k)/k from the series for -log Gamma(1+z).
const GAMMA_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_gamma(x FLOAT64, logarithm BOOL) RETURNS FLOAT64 LANGUAGE js AS r"""
if (x === null || Number.isNaN(x) || x === Infinity) return x;
if (x === -Infinity || (x < 0 && Number.isInteger(x))) return logarithm ? Infinity : NaN;
const t = Math.abs(x);
if (t < 1e-16) return logarithm ? -Math.log(t) : 1 / x;
const n = Math.round(x), y = x - n;
if (t > 190) {
  if (!logarithm) return x > 0 ? Infinity : Math.floor(x) % 2 === 0 ? 0 : -0;
  // Stirling for the positive argument and reflection for the negative one.
  const lg = t * (Math.log(t) - 1) - 0.5 * Math.log(t) + 0.9189385332046727
    + (1 / 12 - 1 / (360 * t * t)) / t;
  return x > 0 ? lg : Math.log(Math.PI / Math.abs(Math.sin(Math.PI * y))) - Math.log(t) - lg;
}
const scale = 1n << 160n, z = BigInt(y * Number(scale));
const coefficients = [
  -10802617986643946n,
  186646207447939887n,
  -1643581867785172253n,
  1725591292856044026n,
  189671048128502557955n,
  -3241750386535329856317n,
  27256756229140296995203n,
  -34500485694201871997597n,
  -2531841782138963826818924n,
  39987123958271416718943545n,
  -300226569936706840059339297n,
  195454174380384889583561794n,
  25056076465472547088546428208n,
  -335962058160964063282372645145n,
  2064196640281797084821003328264n,
  1734352673327364844542104002251n,
  -172641240354319502047130870098024n,
  1792938973812777198924090741329082n,
  -7816289848013047171920195582560506n,
  -30082468974483054497910161144544507n,
  745419952610860461834635656411593362n,
  -5402887464539665127047721510090297377n,
  11373790759561686444890061008175307878n,
  152496984757134337824518193910132103938n,
  -1726434718904139031141483026399281282803n,
  7310442362333462234826296487920572972041n,
  8938683009271108971967906845038659469572n,
  -300534196331920975702746448658671205478990n,
  1655921154681749303592936438838941395127899n,
  -1827598271623135375697806113912112680898810n,
  -29427123229541969150206967964396664502177566n,
  187145697370916287528130080033384325442063129n,
  -314576059140845471028615649070196002940957805n,
  -1702894343266928890986681926248297761053434572n,
  10550497374796984155371861162282481415195987910n,
  -14062527142343526453083937764032811766915066645n,
  -61672058144582869089599781763445504584735250578n,
  243396453214033957217893682928811652474412562255n,
  -61386919874542532044566254416889523385531382455n,
  -958566875416286093701524465095026443658309164474n,
  843601639346636067534507714909991514974934977595n,
  1461501637330902918203684832716283019655932542976n,
];
let v = 0n;
for (const c of coefficients) v = c + ((v * z) >> 160n);
let p = scale;
for (let i = Math.min(n, 1); i < Math.max(n, 1); i++) {
  p = p * (BigInt(i) * scale + z) / scale;
}
const num = n > 0 ? p : scale, den = n > 0 ? v : p * v / scale;
const mag = den < 0n ? -den : den;
// Subtract before rounding near a zero of log Gamma.
const diff = num - mag;
if (logarithm && diff * 2n > -mag && diff < mag) return Math.log1p(Number(diff) / Number(mag));
// Scale large products before conversion to avoid intermediate overflow.
const a = num >> 800n ? 512 : 0, b = mag >> 800n ? 512 : 0;
const q = Number(num >> BigInt(a)) / Number(mag >> BigInt(b));
return logarithm ? Math.log(q) + (a - b) * Math.LN2 : (den < 0n ? -q : q) * 2 ** (a - b);
""""#;
/// Why a conversion needing a temporary function is refused for a view.
pub const JAVASCRIPT_VIEW_REFUSAL: &str = "BigQuery views cannot call temporary functions, and BigQuery computes this function only in a temporary JavaScript function";
/// Why an effect statement needing a temporary function is refused.
pub const JAVASCRIPT_EFFECT_REFUSAL: &str =
    "no rule defines the temporary JavaScript function this statement needs within a script";
/// Print the exact binary significand scaled by a power of ten, rounding ties to even.
const FIXED_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_fixed(x FLOAT64, places FLOAT64) RETURNS STRING LANGUAGE js AS r"""
if (x === null) return null;
const sign = x < 0 || Object.is(x, -0) ? '-' : '';
if (!Number.isFinite(x)) return sign + 'inf';
const view = new DataView(new ArrayBuffer(8));
view.setFloat64(0, Math.abs(x));
const hi = view.getUint32(0), exponent = hi >>> 20;
const mantissa = (BigInt(hi & 0xfffff) << 32n) + BigInt(view.getUint32(4)) + (exponent ? 1n << 52n : 0n);
const shift = Math.max(1, exponent) - 1075;
const a = (mantissa * 10n ** BigInt(places)) << BigInt(Math.max(shift, 0));
const b = 1n << BigInt(Math.max(-shift, 0));
let q = a / b;
const twice = 2n * (a % b);
if (twice > b || (twice === b && q % 2n)) ++q;
const n = Number(places), digits = String(q).padStart(n + 1, '0');
return sign + (n ? digits.slice(0,-n) + '.' + digits.slice(-n) : digits);
""""#;
/// Round the decimal ratio once, to a 24-bit significand. A DOUBLE intermediary can move a value onto a tie.
const FLOAT32_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_float32(t STRING) RETURNS FLOAT64 LANGUAGE js AS r"""
if (t === null) return null;
const s = t.replace(/^[ \t\r\n]+|[ \t\r\n]+$/g, '');
const sign = s.startsWith('-') ? -1 : 1;
if (/^[+-]?inf(inity)?$/i.test(s)) return sign * Infinity;
if (/^[+-]?nan$/i.test(s)) return NaN;
const m = /^[-+]?(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/.exec(s);
if (!m || !(m[1] || m[2]) || s.length > 1024) throw new Error('Bad double value for FLOAT');
const digits = (m[1] + (m[2] || '')).replace(/^0+/, '');
const power = Number(m[3] || 0) - (m[2] || '').length;
if (!digits || digits.length + power < -45) return sign * 0;
if (digits.length + power > 39) return sign * Infinity;
let a = BigInt(digits) * 10n ** BigInt(Math.max(0, power));
let b = 10n ** BigInt(Math.max(0, -power));
let e = a.toString(2).length - b.toString(2).length;
if ((a << BigInt(Math.max(0, -e))) < (b << BigInt(Math.max(0, e)))) --e;
const shift = Math.max(-149, e - 23);
if (shift < 0) a <<= BigInt(-shift); else b <<= BigInt(shift);
let q = a / b;
const twice = 2n * (a % b);
if (twice > b || (twice === b && q % 2n)) ++q;
return sign * Math.fround(Number(q) * 2 ** shift);
""""#;
/// DuckDB's DOUBLE % uses a truncating remainder, unlike its floor-based fmod function.
const REMAINDER_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_remainder(x FLOAT64, y FLOAT64) RETURNS FLOAT64 LANGUAGE js AS r"""
return x === null || y === null ? null : x % y;
""""#;
/// By symmetry each intermediate coefficient grows, so an overflow cannot be undone by a later division.
const BINOM_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_binom(x INT64, y INT64) RETURNS INT64 LANGUAGE js AS r"""
if (x === null || y === null) return null;
const n = BigInt(x), k = BigInt(y);
if (n < 0n || k < 0n) throw new Error('Out of Range Error: binom with negative input is undefined');
if (k > n) return 0n;
const limit = k < n-k ? k : n-k;
let result = 1n;
for (let i = 1n; i <= limit; ++i) {
  result = result * (n - i + 1n) / i;
  if (result >= 2n ** 63n) throw new Error('Integer Overflow in binom');
}
return result;
""""#;
/// DuckDB's gcd over BIGINT: Euclid's algorithm with C's truncating remainder, and abs raising for the minimum.
const GCD_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_gcd(x INT64, y INT64) RETURNS INT64 LANGUAGE js AS r"""
if (x === null || y === null) return null;
const MIN = -(2n ** 63n);
const abs = (v) => {
  if (v === MIN) throw new Error("Out of Range Error: Overflow on abs(-9223372036854775808)");
  return v < 0n ? -v : v;
};
let a = BigInt(x), b = BigInt(y);
if ((a === MIN && b === -1n) || (a === -1n && b === MIN)) return 1n;
while (true) {
  if (a === 0n) return abs(b);
  b %= a;
  if (b === 0n) return abs(a);
  a %= b;
}
""""#;
/// DuckDB's lcm over BIGINT: `x * (y / gcd(x, y))` checked against BIGINT's range, then abs.
const LCM_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_lcm(x INT64, y INT64) RETURNS INT64 LANGUAGE js AS r"""
if (x === null || y === null) return null;
const MIN = -(2n ** 63n), MAX = 2n ** 63n - 1n;
const abs = (v) => {
  if (v === MIN) throw new Error("Out of Range Error: Overflow on abs(-9223372036854775808)");
  return v < 0n ? -v : v;
};
const gcd = (a, b) => {
  if ((a === MIN && b === -1n) || (a === -1n && b === MIN)) return 1n;
  while (true) {
    if (a === 0n) return abs(b);
    b %= a;
    if (b === 0n) return abs(a);
    a %= b;
  }
};
const a = BigInt(x), b = BigInt(y);
if (a === 0n || b === 0n) return 0n;
const product = a * (b / gcd(a, b));
if (product < MIN || product > MAX) throw new Error("Out of Range Error: lcm value is out of range");
return abs(product);
""""#;
/// DuckDB's damerau_levenshtein: the Lowrance-Wagner distance over code points.
const DAMERAU_LEVENSHTEIN_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_damerau_levenshtein(x STRING, y STRING) RETURNS INT64 LANGUAGE js AS r"""
if (x === null || y === null) return null;
function points(text) {
  return Array.from(text, (character) => character.codePointAt(0));
}
const s = points(x), t = points(y), n = s.length, m = t.length;
if (n === 0) return m;
if (m === 0) return n;
const inf = n + m + 1;
const d = Array.from({ length: n + 2 }, () => new Array(m + 2).fill(inf));
for (let i = 0; i <= n; i++) d[i + 1][1] = i;
for (let j = 1; j <= m; j++) d[1][j + 1] = j;
const lastRow = new Map();
for (let i = 0; i < n; i++) {
  let lastColumn = 0;
  for (let j = 0; j < m; j++) {
    const i1 = lastRow.get(t[j]) || 0, j1 = lastColumn;
    let cost = 1;
    if (s[i] === t[j]) {
      cost = 0;
      lastColumn = j + 1;
    }
    d[i + 2][j + 2] = Math.min(
      d[i + 1][j + 1] + cost,
      d[i + 2][j + 1] + 1,
      d[i + 1][j + 2] + 1,
      d[i1][j1] + (i - i1) + 1 + (j - j1),
    );
  }
  lastRow.set(s[i], i + 1);
}
return d[n + 1][m + 1];
""""#;
/// DuckDB's jaro_similarity: rapidfuzz's Jaro similarity over code points, its length and common-character filters against the cutoff included.
const JARO_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_jaro_similarity(x STRING, y STRING, cutoff FLOAT64) RETURNS FLOAT64 LANGUAGE js AS r"""
if (x === null || y === null || cutoff === null) return null;
function points(text) {
  return Array.from(text, (character) => character.codePointAt(0));
}
function jaro(P, T, cutoff) {
  const pLength = P.length, tLength = T.length;
  if (!pLength || !tLength) return 0;
  const shorter = Math.min(pLength, tLength);
  if (!((shorter / pLength + shorter / tLength + 1) / 3 >= cutoff)) return 0;
  if (pLength === 1 && tLength === 1) return P[0] === T[0] ? 1 : 0;
  let pEnd = pLength, tEnd = tLength, bound;
  if (tLength > pLength) {
    bound = Math.trunc(tLength / 2) - 1;
    if (tLength > pLength + bound) tEnd = pLength + bound;
  } else {
    bound = Math.trunc(pLength / 2) - 1;
    if (pLength > tLength + bound) pEnd = tLength + bound;
  }
  let prefix = 0;
  while (prefix < Math.min(pEnd, tEnd) && P[prefix] === T[prefix]) prefix++;
  let common = prefix, transpositions = 0;
  const pView = pEnd - prefix, tView = tEnd - prefix;
  if (pView && tView) {
    const pFlag = new Array(pView).fill(false), tFlag = new Array(tView).fill(false);
    for (let j = 0; j < tView; j++) {
      for (let i = Math.max(0, j - bound); i <= Math.min(pView - 1, j + bound); i++) {
        if (!pFlag[i] && P[prefix + i] === T[prefix + j]) {
          pFlag[i] = tFlag[j] = true;
          common++;
          break;
        }
      }
    }
    if (!common || !((common / pLength + common / tLength + 1) / 3 >= cutoff)) return 0;
    let i = 0;
    for (let j = 0; j < tView; j++) {
      if (!tFlag[j]) continue;
      while (!pFlag[i]) i++;
      if (P[prefix + i] !== T[prefix + j]) transpositions++;
      i++;
    }
  }
  transpositions = Math.trunc(transpositions / 2);
  const similarity = (common / pLength + common / tLength + (common - transpositions) / common) / 3;
  return similarity >= cutoff ? similarity : 0;
}
return jaro(points(x), points(y), cutoff);
""""#;
/// DuckDB's jaro_winkler_similarity: the Jaro similarity boosted by a common prefix of up to four characters, weighted 0.1. DuckDB's build computes the boost as one fused multiply-add, which `fma` rounds exactly.
const JARO_WINKLER_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_jaro_winkler_similarity(x STRING, y STRING, cutoff FLOAT64) RETURNS FLOAT64 LANGUAGE js AS r"""
if (x === null || y === null || cutoff === null) return null;
function points(text) {
  return Array.from(text, (character) => character.codePointAt(0));
}
function jaro(P, T, cutoff) {
  const pLength = P.length, tLength = T.length;
  if (!pLength || !tLength) return 0;
  const shorter = Math.min(pLength, tLength);
  if (!((shorter / pLength + shorter / tLength + 1) / 3 >= cutoff)) return 0;
  if (pLength === 1 && tLength === 1) return P[0] === T[0] ? 1 : 0;
  let pEnd = pLength, tEnd = tLength, bound;
  if (tLength > pLength) {
    bound = Math.trunc(tLength / 2) - 1;
    if (tLength > pLength + bound) tEnd = pLength + bound;
  } else {
    bound = Math.trunc(pLength / 2) - 1;
    if (pLength > tLength + bound) pEnd = tLength + bound;
  }
  let prefix = 0;
  while (prefix < Math.min(pEnd, tEnd) && P[prefix] === T[prefix]) prefix++;
  let common = prefix, transpositions = 0;
  const pView = pEnd - prefix, tView = tEnd - prefix;
  if (pView && tView) {
    const pFlag = new Array(pView).fill(false), tFlag = new Array(tView).fill(false);
    for (let j = 0; j < tView; j++) {
      for (let i = Math.max(0, j - bound); i <= Math.min(pView - 1, j + bound); i++) {
        if (!pFlag[i] && P[prefix + i] === T[prefix + j]) {
          pFlag[i] = tFlag[j] = true;
          common++;
          break;
        }
      }
    }
    if (!common || !((common / pLength + common / tLength + 1) / 3 >= cutoff)) return 0;
    let i = 0;
    for (let j = 0; j < tView; j++) {
      if (!tFlag[j]) continue;
      while (!pFlag[i]) i++;
      if (P[prefix + i] !== T[prefix + j]) transpositions++;
      i++;
    }
  }
  transpositions = Math.trunc(transpositions / 2);
  const similarity = (common / pLength + common / tLength + (common - transpositions) / common) / 3;
  return similarity >= cutoff ? similarity : 0;
}
"#,
    include_str!("math/fma.js"),
    r#"const P = points(x), T = points(y);
let prefix = 0;
while (prefix < Math.min(P.length, T.length, 4) && P[prefix] === T[prefix]) prefix++;
let jaroCutoff = cutoff;
if (jaroCutoff > 0.7) {
  const weight = prefix * 0.1;
  jaroCutoff = weight >= 1 ? 0.7 : Math.max(0.7, (weight - jaroCutoff) / (weight - 1));
}
let similarity = jaro(P, T, jaroCutoff);
if (similarity > 0.7) similarity = fma(prefix * 0.1, 1 - similarity, similarity);
return similarity >= cutoff ? similarity : 0;
""""#
);
/// C's nextafter, as DuckDB computes it over DOUBLE: the next double from `x` toward `y`.
const NEXTAFTER_HELPER: &str = r#"CREATE TEMP FUNCTION sqlbabel_nextafter(x FLOAT64, y FLOAT64) RETURNS FLOAT64 LANGUAGE js AS r"""
if (x === null || y === null) return null;
if (Number.isNaN(x)) return x;
if (Number.isNaN(y)) return y;
if (x === y) return y;
if (x === 0) return y > 0 ? 5e-324 : -5e-324;
const view = new DataView(new ArrayBuffer(8));
view.setFloat64(0, x);
const bits = view.getBigUint64(0);
view.setBigUint64(0, (x < y) === (x > 0) ? bits + 1n : bits - 1n);
return view.getFloat64(0);
""""#;

/// The helper shared by gamma and lgamma.
pub const GAMMA_NAME: &str = "sqlbabel_gamma";
/// Largest signed and unsigned widths whose whole domains fit BIGINT.
pub const BIGINT_BITS: u8 = 64;
pub const UINT_BITS: u8 = 32;

/// Preserve member order and duplicates. Parse strings independently and keep integer tokens as text.
const JSON_MEMBERS_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_members(doc STRING, op STRING, member_key STRING, replacement STRING) RETURNS STRING LANGUAGE js AS r"""
if (doc === null || replacement === null) return null;
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    include_str!("json/quote.js"),
    r#"const root = read(0);
if (op === 'keys') {
  const pair = member_key === null ? [null, root] : (root.members || []).find(p => p[0] === member_key);
  return pair ? JSON.stringify((pair[1].members || []).map(p => p[0])) : null;
}
if (root.members && member_key !== null) {
  let seen = false;
  root.members = root.members.filter(p => {
    if (p[0] !== member_key) return true;
    const first = !seen;
    seen = true;
    if (op === 'insert') return true;
    if (op === 'remove' || !first) return false;
    p[1] = replacement;
    return true;
  });
  if (!seen && (op === 'insert' || op === 'set')) root.members.push([member_key, replacement]);
}
"#,
    include_str!("json/writer.js"),
    r#"return write(root, '');
""""#
);

/// Merge or compare two documents without a round trip through BigQuery JSON.
const JSON_PAIR_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_pair(a STRING, b STRING, op STRING) RETURNS STRING LANGUAGE js AS r"""
function parse(doc) {
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    r#"return read(0);
}
"#,
    include_str!("json/quote.js"),
    include_str!("json/writer.js"),
    r#"if (b === null || (a === null && op === 'contains')) return null;
const x = a === null ? 'null' : parse(a), y = parse(b);
function get(v,k) { return v.members.find(p => p[0] === k)?.[1]; }
// Equality searches the right object cyclically, starting after the last match.
// Containment instead reads the first occurrence of each key.
function equal(u,v) {
  if (u === v) return true;
  if (u.items && v.items) return u.items.length === v.items.length && u.items.every((s,i) => equal(s,v.items[i]));
  if (!u.members || !v.members || u.members.length !== v.members.length) return false;
  let i = 0;
  return u.members.every(([k,s]) => {
    for (let n = 0; n < v.members.length; n++) {
      const [key,t] = v.members[i++ % v.members.length];
      if (key === k) return equal(s,t);
    }
    return false;
  });
}
function subset(u,v) {
  if (equal(u,v)) return true;
  if (u.items && v.items) return v.items.every(t => u.items.some(s => subset(s,t)));
  if (u.members && v.members) return v.members.every(([k,t]) => {const s = get(u,k); return s !== undefined && subset(s,t);});
  return false;
}
function contains(u,v) {
  return subset(u,v) || (u.items || []).some(s => contains(s,v)) || (u.members || []).some(p => contains(p[1],v));
}
function merge(u,v) {
  if (deep && v === 'null') return u;
  if (!u.members || !v.members) return v;
  const members = [];
  for (const [k,s] of u.members) {
    const t = get(v,k);
    if (t === undefined) members.push([k,diff ? 'null' : s]);
    else if (deep && t === 'null') members.push([k,s]);
  }
  for (const [k,t] of v.members) {
    if (!diff && t === 'null') continue;
    const s = get(u,k);
    if (diff && s !== undefined && !s.members && equal(s,t)) continue;
    const r = merge(!deep && !diff && !s?.members ? {members:[]} : s ?? 'null', t);
    if (diff && s?.members && r.members && !r.members.length) continue;
    members.push([k,r]);
  }
  return {members};
}
const deep = op === 'deep_merge', diff = op === 'merge_patch_diff';
return op === 'contains' ? String(contains(x,y)) : write(merge(x,y),'');
""""#
);

/// Infer types before printing numbers: the integer token -0 is signed even though it prints as 0.
const JSON_STRUCTURE_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_structure(docs ARRAY<STRING>) RETURNS STRING LANGUAGE js AS r"""
if (docs === null || !docs.length || docs[0] === null) return null;
function parse(doc) {
"#,
    include_str!("json/tokens.js"),
    r#"  return t;
}
return read(0);
}
"#,
    include_str!("json/quote.js"),
    r#"
function shape(values) {
  const types = new Set();
  const fields = new Map(), children = [];
  for (const v of values) {
    if (v === 'null') continue;
    if (v.members) {
      types.add('OBJECT');
      for (const [k,s] of v.members) {
        if (!fields.has(k)) fields.set(k,[]);
        fields.get(k).push(s);
      }
    } else if (v.items) {
      types.add('ARRAY');
      for (const child of v.items) children.push(child);
    } else if (v[0] === '"') types.add('VARCHAR');
    else if (v === 'true' || v === 'false') types.add('BOOLEAN');
    else if (/[.eE]/.test(v) || BigInt(v) > 18446744073709551615n || BigInt(v) < -9223372036854775808n) types.add('DOUBLE');
    else types.add(v[0] === '-' ? 'BIGINT' : 'UBIGINT');
  }
  if (!types.size) return '"NULL"';
  if (types.size > 1) {
    if (['ARRAY','OBJECT','BOOLEAN','VARCHAR'].some(t => types.has(t))) return '"JSON"';
    return types.has('DOUBLE') ? '"DOUBLE"' : '"HUGEINT"';
  }
  if (types.has('ARRAY')) return '[' + shape(children) + ']';
  if (!types.has('OBJECT')) return quote([...types][0]);
  if (!fields.size) return '"JSON"';
  return '{' + Array.from(fields, ([k,vs]) => quote(k) + ':' + shape(vs)).join(',') + '}';
}
const result = shape(docs.map(parse));
// A mixed shape collapses to JSON. Only surviving object fields depend on row order.
if (result.includes('{') && docs.some(doc => doc !== docs[0])) {
  throw new Error("DuckDB writes a group's values in the order rows arrive, and these rows hold values that differ");
}
return result;
""""#
);

/// UTF-8 sorts by code point, unlike JavaScript's default UTF-16 ordering.
const JSON_NORMALIZE_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_normalize(doc STRING) RETURNS STRING LANGUAGE js AS r"""
if (doc === null) return null;
const op = 'normalize';
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    include_str!("json/quote.js"),
    include_str!("json/writer.js"),
    r#"function compare([a],[b]) {
  for (let n = 0; n < Math.min(a.length,b.length); n++) {
    const delta = a.codePointAt(n) - b.codePointAt(n);
    if (delta) return delta;
  }
  return a.length - b.length;
}
function normalize(v) {
  if (v.items) v.items.forEach(normalize);
  if (!v.members) return;
  v.members.sort(compare);
  for (let n = 0; n < v.members.length; n++) {
    const [key,child] = v.members[n];
    if (n && key === v.members[n-1][0]) throw new Error('DuckDB does not specify the order of repeated keys in json_normalize');
    normalize(child);
  }
}
const root = read(0);
normalize(root);
return write(root, '');
""""#
);

/// Number keys and values in traversal order, skipping closing delimiters.
const JSON_EACH_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_each(doc STRING, path STRING) RETURNS ARRAY<STRUCT<k STRING, val STRING, t STRING, atom STRING, idx STRING, full_path STRING, base_path STRING>> LANGUAGE js AS r"""
if (doc === null) return [];
const op = 'each';
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    include_str!("json/quote.js"),
    include_str!("json/writer.js"),
    r#"
"#,
    include_str!("json/nodes.js"),
    r#"function row(k,v,full) {
  const t = kind(nodes[id]), text = write(v,'');
  const atom = v.members || v.items || v === 'null' ? null : text;
  const result = {k, val:text, t, atom, idx:String(id), full_path:full, base_path:path};
  id += size(v);
  return result;
}
if (root.items) {
  id++;
  return root.items.map((v,n) => row(String(n),v,path+'['+n+']'));
}
if (!root.members) return [row(null,root,path)];
id++;
return root.members.map(([k,v]) => {
  id++;
  const part = /^[A-Za-z][A-Za-z0-9_]*$/.test(k) ? k : '"' + k.replace(/["\\]/g,'\\$&') + '"';
  return row(k,v,path+'.'+part);
});
""""#
);

/// A NULL document returns a NULL struct. A missing field in a non-strict read returns a struct holding NULL.
const JSON_TRANSFORM_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_transform(doc STRING, field_name STRING, as_integer BOOL, strict_mode BOOL) RETURNS STRUCT<val STRING> LANGUAGE js AS r"""
if (doc === null) return null;
const op = 'transform';
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    include_str!("json/quote.js"),
    include_str!("json/writer.js"),
    r#"
const root = read(0);
if (root === 'null') return null;
const pairs = (root.members || []).filter(p => p[0] === field_name);
if (strict_mode && !root.members) throw new Error('Invalid Input Error: Expected OBJECT');
if (strict_mode && pairs.length !== 1) {
  const reason = pairs.length ? ' has duplicate key ' : ' does not have key ';
  throw new Error('Invalid Input Error: Object ' + write(root,'') + reason + quote(field_name));
}
if (!pairs.length || pairs[0][1] === 'null') return {val:null};
const v = pairs[0][1];
if (!as_integer) {
  if (v[0] === '"') return {val:JSON.parse(v)};
  // DuckDB casts a scalar DOUBLE to VARCHAR but serializes nested values as JSON.
  if (typeof v === 'string' && /[.e]/.test(v)) {
    const n = Number(v), magnitude = Math.abs(n);
    if (Number.isFinite(n) && magnitude > 0 && (magnitude < 1e-4 || magnitude >= 1e16))
      return {val:n.toExponential().replace(/e-([0-9])$/, 'e-0$1')};
  }
  return {val:write(v,'')};
}
let n = NaN;
if (v === 'true' || v === 'false') n = Number(v === 'true');
else if (v[0] === '"') {
  const s = JSON.parse(v);
  if (/^-?(0|[1-9][0-9]*)$/.test(s)) n = Number(s);
  else if (/[0-9]/.test(s)) throw new Error('JSON integer field has noncanonical numeric text');
} else if (typeof v === 'string') {
  const x = Number(v), lo = Math.floor(x);
  n = x - lo === 0.5 ? lo + Math.abs(lo % 2) : Math.round(x);
}
if (n >= -2147483648 && n <= 2147483647) return {val:String(n)};
if (strict_mode) throw new Error('Invalid Input Error: Failed to cast value to numerical: ' + write(v,''));
return {val:null};
""""#
);

/// A depth-first walk includes the selected node. Only its parent is NULL.
const JSON_TREE_HELPER: &str = concat!(
    r#"CREATE TEMP FUNCTION sqlbabel_json_tree(doc STRING, path STRING) RETURNS ARRAY<STRUCT<k STRING, val STRING, t STRING, atom STRING, idx STRING, parent_id STRING, full_path STRING, base_path STRING>> LANGUAGE js AS r"""
if (doc === null) return [];
const op = 'tree';
"#,
    include_str!("json/tokens.js"),
    include_str!("json/scalars.js"),
    include_str!("json/quote.js"),
    include_str!("json/writer.js"),
    include_str!("json/nodes.js"),
    r#"
const rows = [];
function visit(k,v,full,base,parent_id) {
  const t = kind(nodes[id]), val = write(v,''), idx = String(id++);
  const atom = v.members || v.items || v === 'null' ? null : val;
  rows.push({k,val,t,atom,idx,parent_id,full_path:full,base_path:base});
  if (v.items) v.items.forEach((x,n) => visit(String(n),x,full+'['+n+']',full,idx));
  if (v.members) for (const [key,x] of v.members) {
    id++;
    const part = /^[A-Za-z][A-Za-z0-9_]*$/.test(key) ? key : '"' + key.replace(/["\\]/g,'\\$&') + '"';
    visit(key,x,full+'.'+part,full,idx);
  }
}
visit(null,root,path,path,null);
return rows;
""""#
);
