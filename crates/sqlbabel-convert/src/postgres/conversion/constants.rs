//! The PostgreSQL conversion rules, the functions they accept, and the errors their guards raise.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::models::{DateUnit, IntervalUnit, PostgresType};

/// A query block: its source, filter, ordering and limit.
pub const SELECT_RULE: &str = "rule.postgres.select";
/// The input rows, `(VALUES ...) AS input(...)`, read as a parenthesised DuckDB `VALUES` list.
pub const FIXTURE_RULE: &str = "rule.postgres.fixture";
/// `GROUP BY` input columns and `HAVING`, or a block whose aggregates make it one group.
pub const GROUP_RULE: &str = "rule.postgres.group_by";
/// The aggregates DuckDB computes as PostgreSQL does, with `DISTINCT`, `FILTER` and `WITHIN GROUP`.
pub const AGGREGATE_RULE: &str = "rule.postgres.aggregate";
/// The aggregates [`AGGREGATE_RULE`] converts outside `WITHIN GROUP`, for which other argument types are ones PostgreSQL has no such aggregate of.
pub const PLAIN_AGGREGATES: &[&str] = &[
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "bool_and",
    "bool_or",
    "every",
    "bit_and",
    "bit_or",
    "bit_xor",
    "string_agg",
    "regr_count",
    "regr_avgx",
    "regr_avgy",
];
/// Every PostgreSQL aggregate a call may name, converted or not: a call naming one makes its block aggregate.
pub const AGGREGATE_NAMES: &[&str] = &[
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "bool_and",
    "bool_or",
    "every",
    "bit_and",
    "bit_or",
    "bit_xor",
    "string_agg",
    "array_agg",
    "any_value",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "variance",
    "var_pop",
    "var_samp",
    "corr",
    "covar_pop",
    "covar_samp",
    "regr_count",
    "regr_avgx",
    "regr_avgy",
    "regr_intercept",
    "regr_r2",
    "regr_slope",
    "regr_sxx",
    "regr_sxy",
    "regr_syy",
    "json_agg",
    "jsonb_agg",
    "json_agg_strict",
    "jsonb_agg_strict",
    "json_object_agg",
    "jsonb_object_agg",
    "json_object_agg_strict",
    "jsonb_object_agg_strict",
    "json_object_agg_unique",
    "jsonb_object_agg_unique",
    "json_object_agg_unique_strict",
    "jsonb_object_agg_unique_strict",
    "json_arrayagg",
    "json_objectagg",
    "xmlagg",
    "range_agg",
    "range_intersect_agg",
    "mode",
    "percentile_cont",
    "percentile_disc",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
];
/// The hypothetical-set aggregates, which PostgreSQL takes only `WITHIN GROUP` or as window functions over `OVER`.
pub const HYPOTHETICAL_AGGREGATES: &[&str] = &["rank", "dense_rank", "percent_rank", "cume_dist"];
/// The ordered-set aggregates, which PostgreSQL takes only `WITHIN GROUP`.
pub const ORDERED_SET_AGGREGATES: &[&str] = &["mode", "percentile_cont", "percentile_disc"];
/// The functions PostgreSQL computes only over a window.
pub const WINDOW_ONLY_FUNCTIONS: &[&str] = &[
    "row_number",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
];
/// Ranking, offset and value functions and aggregates over a window, with NULL ordering and frames written out.
pub const WINDOW_RULE: &str = "rule.postgres.window";
/// The divergence a window call reading rows in order relies on: rows tied on every key come in an order neither engine fixes.
pub const ROW_ORDER_DIVERGENCE: &str = "window_row_order";
/// The divergence of an aggregate whose result follows the order rows come in, raised where that order is left open.
pub const AGGREGATE_ORDER_DIVERGENCE: &str = "aggregate_row_order";
/// What the guard of [`AGGREGATE_ORDER_DIVERGENCE`] raises.
pub const AGGREGATE_ORDER_ERROR: &str =
    "the aggregate reads rows holding different values in an order neither engine fixes";
/// The aggregates whose result follows the order they read rows in.
pub const COLLECTED_AGGREGATES: &[&str] = &[
    "array_agg",
    "any_value",
    "string_agg",
    "json_agg",
    "jsonb_agg",
    "json_agg_strict",
    "jsonb_agg_strict",
    "json_object_agg",
    "jsonb_object_agg",
    "json_object_agg_strict",
    "jsonb_object_agg_strict",
    "json_object_agg_unique",
    "jsonb_object_agg_unique",
    "json_object_agg_unique_strict",
    "jsonb_object_agg_unique_strict",
];
/// The error a JSON object aggregate raises after the rejected-argument fragment for a NULL key.
pub const NULL_KEY_ERROR: &str = "null value not allowed for object key";
/// The error a unique JSON object aggregate raises after the rejected-argument fragment for a repeated key.
pub const DUPLICATE_KEY_ERROR: &str = "duplicate JSON object key value";
/// What the row-order guard says after its divergence's tag.
pub const ROW_ORDER_ERROR: &str =
    "a window call reads rows tied on every ORDER BY key, whose order neither engine fixes";
/// The divergence the exact float sum relies on: PostgreSQL adds a group's doubles in the order it reads them, which DuckDB need not share.
pub const FLOAT_SUM_DIVERGENCE: &str = "float_sum_order";
/// The error `avg` and `regr_avgx`/`regr_avgy` of doubles raise where PostgreSQL's running sums of squares, which they also keep, may overflow.
pub const UNREAD_SQUARES_ERROR: &str =
    "no rule reads doubles whose sums of squares may overflow, where PostgreSQL raises";
/// Below this magnitude, 2^24, a whole double's square and the sums and differences the float statistics keep over two such rows are exact.
pub const EXACT_WHOLE_BOUND: &str = "16777216";
/// The largest finite magnitude times the row count below which PostgreSQL's sums of squares cannot overflow (each term at most (2mn)², the sum 8nm²).
pub const SQUARES_BOUND: &str = "1e153";
/// The node kind of an aggregate call.
pub const AGGREGATE_CALL_KIND: &str = "aggregate_function";
/// The aggregate whose own ORDER BY a rule converts, and which PostgreSQL rejects over a window.
pub const STRING_AGG: &str = "string_agg";
/// The most arguments `lag` and `lead` take after their input: an offset and a default.
pub const MAX_LAG_OPTIONS: usize = 2;
/// The most digits a frame offset literal may have, to stay below 10^9.
pub const MAX_FRAME_OFFSET_DIGITS: usize = 9;
/// The frame kinds as DuckDB writes them.
pub const ROWS_FRAME: &str = "ROWS";
pub const RANGE_FRAME: &str = "RANGE";
pub const GROUPS_FRAME: &str = "GROUPS";
/// A column reference.
pub const COLUMN_RULE: &str = "rule.postgres.column";
/// A literal number, string, boolean or `NULL`, typed as PostgreSQL types it.
pub const LITERAL_RULE: &str = "rule.postgres.literal";
/// A cast whose source and target types DuckDB converts the same way, or with PostgreSQL's reading of text written out.
pub const CAST_RULE: &str = "rule.postgres.cast";
/// Dates, timestamps, times and intervals: their literals, arithmetic, constructors and PostgreSQL's interval text.
pub const DATETIME_RULE: &str = "rule.postgres.datetime";
/// The syntax key of `*` beside an interval operand, the datetime operator form a refused product names; the statement reader keys it the same.
pub const DATETIME_STAR: &str = "datetime_star";
/// `+`, `-`, `*` and unary minus on exact numbers, which raise on integer overflow in both engines.
pub const ARITHMETIC_RULE: &str = "rule.postgres.arithmetic";
/// `+`, `-`, `*` and `/` on DOUBLE, raising on overflow, underflow and a zero divisor as PostgreSQL does.
pub const FLOAT_ARITHMETIC_RULE: &str = "rule.postgres.float_arithmetic";
/// `/` and `%` on integers: truncating, raising on a zero divisor, and `%` by -1 giving 0.
pub const DIVISION_RULE: &str = "rule.postgres.division";
/// `=`, `<>`, `<`, `<=`, `>`, `>=` and `IS [NOT] DISTINCT FROM` on values of one type family.
pub const COMPARISON_RULE: &str = "rule.postgres.comparison";
/// `AND`, `OR`, `NOT` and the truth tests `IS [NOT] TRUE`, `FALSE` and `UNKNOWN`.
pub const BOOLEAN_RULE: &str = "rule.postgres.boolean";
/// `IS [NOT] NULL`, `ISNULL` and `NOTNULL`.
pub const NULL_TEST_RULE: &str = "rule.postgres.null_test";
/// `[NOT] BETWEEN [SYMMETRIC]` on values of one type family.
pub const BETWEEN_RULE: &str = "rule.postgres.between";
/// `[NOT] IN` a list of values of one type family.
pub const IN_LIST_RULE: &str = "rule.postgres.in_list";
/// A simple or searched `CASE` whose results share one type.
pub const CASE_RULE: &str = "rule.postgres.case";
/// `&`, `|`, `#` and `~` on integers.
pub const BITWISE_RULE: &str = "rule.postgres.bitwise";
/// Bit strings as DuckDB `BIT`: literals, casts, `&`, `|`, `#`, `~`, shifts, `||` and the bit string functions.
pub const BIT_STRING_RULE: &str = "rule.postgres.bit_string";
/// A function DuckDB has under the same or another name with the same results.
pub const SAME_FUNCTION_RULE: &str = "rule.postgres.same_function";
/// A number function such as SIGN, CEIL or ROUND, typed and rounded as PostgreSQL types and rounds it.
pub const NUMBER_FUNCTION_RULE: &str = "rule.postgres.number_function";
/// `pg_size_bytes` of a literal size, folded as PostgreSQL reads it, its invalid size, numeric input and range errors included; of a column, read digit by digit, an exponent raising the `size_exponent` divergence.
pub const SIZE_BYTES_RULE: &str = "rule.postgres.size_bytes";
/// The one-argument number functions PostgreSQL defines only over numbers, and `trunc` also over macaddr, which conversion holds no value of, so it rejects their other arguments.
pub const NUMBER_ONLY_FUNCTIONS: &[&str] = &[
    "degrees",
    "radians",
    "sqrt",
    "|/",
    "ceil",
    "ceiling",
    "floor",
    "round",
    "sign",
    "factorial",
    "scale",
    "min_scale",
    "trim_scale",
    "trunc",
];
/// The JSON functions returning `record`, whose row type PostgreSQL determines only from a column definition list in FROM, so it rejects them anywhere else.
pub const RECORD_FUNCTIONS: &[&str] = &[
    "json_to_record",
    "json_to_recordset",
    "jsonb_to_record",
    "jsonb_to_recordset",
];
/// How a jsonpath step reads in the DuckDB list of its steps: a key after `K`, `[*]`, `.*`, and a subscript after `I`.
pub const JSONPATH_KEY: &str = "K";
pub const JSONPATH_ALL: &str = "A";
pub const JSONPATH_VALUES: &str = "W";
pub const JSONPATH_INDEX: &str = "I";
/// What `jsonb_path_match` raises unless the path selects one boolean or null (SQLSTATE 22038).
pub const SINGLE_BOOLEAN_ERROR: &str = "single boolean result is expected";
/// What PostgreSQL raises for `ARRAY[...]` of arrays some NULL or of different lengths (SQLSTATE 2202E).
pub const MATCHING_DIMENSIONS_ERROR: &str =
    "multidimensional arrays must have array expressions with matching dimensions";
/// What `array_fill` raises for NULL dimensions, and for a NULL among them (SQLSTATE 22004).
pub const NULL_DIMENSIONS_ERROR: &str = "dimension array or low bound array cannot be null";
pub const NULL_DIMENSION_ERROR: &str = "dimension values cannot be null";
/// The most dimensions and elements a PostgreSQL array has; past them it raises 54000, which no kind matches.
pub const MAX_ARRAY_DIMENSIONS: usize = 6;
pub const MAX_ARRAY_SIZE: i64 = 134_217_727;
/// What converted SQL raises where PostgreSQL raises its array limits, which no kind matches.
pub const ARRAY_LIMIT_ERROR: &str = "no rule raises PostgreSQL's array limits";
/// What PostgreSQL's `array_in` raises for array text it cannot read, such as an empty element (SQLSTATE 22P02).
pub const MALFORMED_ARRAY_ERROR: &str = "malformed array literal";
/// The JSON functions filling the row type of their first argument, which PostgreSQL rejects for a first argument of any other type.
pub const POPULATE_FUNCTIONS: &[&str] = &[
    "json_populate_record",
    "jsonb_populate_record",
    "json_populate_recordset",
    "jsonb_populate_recordset",
    "jsonb_populate_record_valid",
];
/// `pg_typeof(x)`, folded to the name of the type conversion tracks for `x`.
pub const TYPE_OF_RULE: &str = "rule.postgres.type_of";
/// A string function DuckDB computes as PostgreSQL does in the C collation, case changing ASCII letters only.
pub const STRING_FUNCTION_RULE: &str = "rule.postgres.string_function";
/// `integer[]` and `text[]` as DuckDB lists of one dimension from 1: literals, constructors, subscripts, slices, `||`, `&&`, `@>`, `<@` and the array functions.
pub const ARRAY_RULE: &str = "rule.postgres.array";
/// `json` and `jsonb` as DuckDB's JSON: literals read by PostgreSQL's input rules, text read at run time guarded, the operators `->`, `->>`, `#>`, `#>>`, `?`, `?|`, `?&`, jsonb `-` and `||`, IS JSON, the JSON builders, extractors and set-returning calls.
pub const JSON_RULE: &str = "rule.postgres.json";
/// The deepest nesting a JSON literal is read to at convert time; a deeper one is refused.
pub const JSON_MAX_DEPTH: usize = 64;
/// The most digits an integer in JSON has where DuckDB's JSON functions keep it as written.
pub const JSON_MAX_DIGITS: usize = 18;
/// A JSON string, which the run-time guards blank out before they look between tokens.
pub const JSON_STRING: &str = r#""(?:[^"\\]|\\.)*""#;
/// A `\u` escape of a UTF-16 surrogate, which DuckDB's JSON reader rejects unless paired.
pub const JSON_SURROGATE: &str = r"(?i)\\ud[89a-f]";
/// Between a JSON text's strings: what DuckDB's reader accepts and PostgreSQL's rejects, a comma before a closing bracket and NaN or Infinity.
pub const JSON_LENIENT: &str = "(?i),[ \\t\\n\\r]*[]}]|nan|inf";
/// Between a jsonb text's strings: what DuckDB's JSON does not hold as PostgreSQL's jsonb does: a fraction or exponent, an integer of 19 digits or more, a second key, whose order and repeats jsonb rewrites, and the numbers PostgreSQL rejects.
pub const JSONB_UNHELD_TOKENS: &str = "(?i)[.]|[0-9]e|[0-9]{19}|:.*:|nan|inf";
/// Between a json text's strings: the numbers DuckDB's `json()` writes otherwise than as written, a fraction or exponent, `-0` and an integer of 19 digits or more.
pub const JSON_REWRITTEN_TOKENS: &str = "(?i)[0-9][.e]|-0|[0-9]{19}";
/// A `\u` escape, which DuckDB's `json()` may write otherwise than PostgreSQL's json functions.
pub const JSON_UNICODE_ESCAPE: &str = r"\\u";
/// In a jsonb text: the escapes PostgreSQL's jsonb writes otherwise than as written, `\u0000`, which it rejects, and a control's escape in capitals.
pub const JSONB_UNHELD_ESCAPES: &str = r"\\u0000|\\u00[01][A-F]";
/// The controls whose `\u` escapes DuckDB spells in capitals and PostgreSQL in small letters.
pub const JSON_CONTROLS: &str = r"[\x0B\x0E\x0F\x1A-\x1F]";
/// A path step PostgreSQL reads as an array index, as `strtol` reads it.
pub const JSON_INDEX_STEP: &str = r"^[ \t\n\r\x0B\f]*([+-]?[0-9]+)$";
/// A member whose value is JSON null and a comma follows, or else a whole string, so a global scan never starts inside one; replaced by the string alone.
pub const NULL_MEMBER: &str = r#""(?:[^"\\]|\\.)*":null,|("(?:[^"\\]|\\.)*")"#;
/// An object's last member whose value is JSON null, with the comma before it, and the `}` after it, or else a whole string; replaced by the `}` or the string.
pub const LAST_NULL_MEMBER: &str = r#",?"(?:[^"\\]|\\.)*":null(})|("(?:[^"\\]|\\.)*")"#;
/// An empty object or array on a line of DuckDB's pretty JSON, after the line's indent and text: PostgreSQL's `jsonb_pretty` breaks it over two lines.
pub const EMPTY_CONTAINER: &str = r#"(^|\n)( *)((?:[^"\n{\[]|"(?:[^"\\]|\\.)*")*)([{\[])([}\]])"#;
/// Between JSON tokens outside strings, the `,` and `:` after which PostgreSQL's jsonb text puts a space.
pub const JSON_RESPACE: &str = r#"((?:"(?:[^"\\]|\\.)*"|[^",:])*)([,:])"#;
/// The error a JSON literal PostgreSQL rejects raises, read as malformed JSON.
pub const JSON_TEXT_ERROR: &str = "Malformed JSON: invalid input syntax for type json";
/// The error of JSON text DuckDB's reading does not match PostgreSQL's in, such as text with spaces between tokens.
pub const UNREAD_JSON_ERROR: &str = "no rule reads this text as PostgreSQL reads JSON";
/// The error of text holding a control whose JSON escape DuckDB writes otherwise than PostgreSQL.
pub const UNREAD_JSON_TEXT_ERROR: &str =
    "no rule writes this text's controls as PostgreSQL's JSON escapes them";
/// Several relations in FROM: joined by a comma, CROSS, ON, USING or NATURAL, inner or outer, their merged columns taking the value PostgreSQL takes.
pub const JOIN_RULE: &str = "rule.postgres.join";
/// How a joined block's `GROUP BY` keys a merged `USING` column, which no qualified name reads.
pub const MERGED_KEY: &str = "merged:";
/// The name PostgreSQL gives a `VALUES` list in FROM without an alias.
pub const VALUES_RELATION: &str = "*VALUES*";
/// The schema of PostgreSQL's built-in functions and operators, which the search path reads first.
pub const CATALOG_SCHEMA: &str = "pg_catalog";
/// Subqueries as values, EXISTS, IN, ANY, SOME and ALL tests and ARRAY(...), and rows compared element by element.
pub const SUBQUERY_RULE: &str = "rule.postgres.subquery";
/// The relation and column names a subquery's rows take where converted SQL reads them.
pub const SUBQUERY_TABLE: &str = "s";
pub const SUBQUERY_COLUMN: &str = "c";
/// PostgreSQL's error, SQLSTATE 21000, when a subquery used as a value returns more than one row.
pub const SUBQUERY_ROWS_ERROR: &str =
    "more than one row returned by a subquery used as an expression";
/// A set-returning call in the select list, as a lateral source DuckDB numbers WITH ORDINALITY.
pub const SET_RULE: &str = "rule.postgres.set";
/// The set-returning calls the set rule converts.
pub const SET_FUNCTIONS: &[&str] = &[
    "unnest",
    "jsonb_path_query",
    "jsonb_path_query_tz",
    "json_each",
    "json_each_text",
    "jsonb_each",
    "jsonb_each_text",
    "generate_series",
    "generate_subscripts",
    "json_object_keys",
    "jsonb_object_keys",
    "json_array_elements",
    "jsonb_array_elements",
    "json_array_elements_text",
    "jsonb_array_elements_text",
    "regexp_matches",
    "regexp_split_to_table",
    "string_to_table",
];
/// The lateral source a set-returning call becomes, and its element and position columns.
pub const SET_RELATION: &str = "set";

/// The characters that make `record_out` quote a field: a quote, backslash, parenthesis or comma, or C-locale white space, as an RE2 class.
pub const RECORD_SPECIAL: &str = r#"[",\\() \t\n\r\v\f]"#;
pub const SET_ELEMENT: &str = "element";
/// The JSON record functions a `FROM` item reads: an object's record, or one per object of an array.
pub const FROM_RECORD_FUNCTIONS: &[&str] = &[
    "json_to_record",
    "jsonb_to_record",
    "json_to_recordset",
    "jsonb_to_recordset",
    "json_populate_record",
    "jsonb_populate_record",
    "json_populate_recordset",
    "jsonb_populate_recordset",
];
/// The name a JSON record function's object goes by while its fields are read.
pub const RECORD_ELEMENT: &str = "e";
pub const SET_POSITION: &str = "position";
/// The number a set-returning call's input rows take, so each one's set rows stay together after ORDER BY, as PostgreSQL keeps them.
pub const SET_ROW: &str = "row";
/// The syntax keys of `||`, `@>` and `<@` beside an array operand, the array operator forms a refusal names; the statement reader keys them the same.
pub const ARRAY_CONCAT: &str = "array_bar_bar";
pub const ARRAY_CONTAINS: &str = "array_at_gt";
pub const ARRAY_CONTAINED: &str = "array_lt_at";
/// The array functions the array rule converts, for `integer[]` and `text[]` arguments.
pub const ARRAY_FUNCTIONS: &[&str] = &[
    "array_append",
    "array_cat",
    "array_dims",
    "array_length",
    "array_lower",
    "array_ndims",
    "array_position",
    "array_positions",
    "array_prepend",
    "array_remove",
    "array_replace",
    "array_reverse",
    "array_sample",
    "array_shuffle",
    "array_sort",
    "array_to_string",
    "array_upper",
    "cardinality",
    "trim_array",
];
/// PostgreSQL's error when `trim_array` is asked to trim more elements than the array has, or fewer than none; the count follows.
pub const TRIM_ARRAY_ERROR: &str = "number of elements to trim must be between 0 and ";
/// The error `setseed` raises after the rejected-argument fragment for a seed outside [-1, 1], as PostgreSQL's message reads without the seed.
pub const SEED_RANGE_ERROR: &str = "setseed parameter is out of allowed range [-1,1]";
/// PostgreSQL's error when `random(min, max)` has bounds the wrong way round.
pub const RANDOM_BOUNDS_ERROR: &str = "lower bound must be less than or equal to upper bound";
/// The client encoding DuckDB reads and writes text in, which it documents as UTF-8, named as PostgreSQL names it.
pub const CLIENT_ENCODING: &str = "UTF8";
/// PostgreSQL's error when `array_sample` is asked for more elements than the array has, or fewer than none; the count follows.
pub const SAMPLE_SIZE_ERROR: &str = "sample size must be between 0 and ";
/// `bytea` as DuckDB BLOB: literals, casts, `||` and the binary string functions, bytes addressed through their hex digits.
pub const BYTEA_RULE: &str = "rule.postgres.bytea";
/// `LIKE`, `ILIKE`, `SIMILAR TO` and the regular expression matches, a constant pattern read as RE2 reads it.
pub const PATTERN_RULE: &str = "rule.postgres.pattern_match";
/// `ORDER BY` with the null ordering written out: PostgreSQL puts NULLs last ascending.
pub const ORDER_RULE: &str = "rule.postgres.order";

/// The ASCII capital letters, which alone change case in the C collation.
pub const ASCII_UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// The ASCII small letters, in the order of [`ASCII_UPPER`].
pub const ASCII_LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
/// A run of the characters `initcap` starts words after, and a run of the rest, as an RE2 alternation.
pub const INITCAP_WORDS: &str = "[A-Za-z0-9]+|[^A-Za-z0-9]+";
/// An identifier `quote_ident` leaves unquoted, unless a keyword: an ASCII small letter or underscore, then small letters, digits and underscores.
pub const PLAIN_IDENTIFIER: &str = "[a-z_][a-z0-9_]*";
/// The keywords `quote_ident` quotes, PostgreSQL 18's keywords other than its unreserved ones.
pub const QUOTED_KEYWORDS: &[&str] = &[
    "all",
    "analyse",
    "analyze",
    "and",
    "any",
    "array",
    "as",
    "asc",
    "asymmetric",
    "authorization",
    "between",
    "bigint",
    "binary",
    "bit",
    "boolean",
    "both",
    "case",
    "cast",
    "char",
    "character",
    "check",
    "coalesce",
    "collate",
    "collation",
    "column",
    "concurrently",
    "constraint",
    "create",
    "cross",
    "current_catalog",
    "current_date",
    "current_role",
    "current_schema",
    "current_time",
    "current_timestamp",
    "current_user",
    "dec",
    "decimal",
    "default",
    "deferrable",
    "desc",
    "distinct",
    "do",
    "else",
    "end",
    "except",
    "exists",
    "extract",
    "false",
    "fetch",
    "float",
    "for",
    "foreign",
    "freeze",
    "from",
    "full",
    "grant",
    "greatest",
    "group",
    "grouping",
    "having",
    "ilike",
    "in",
    "initially",
    "inner",
    "inout",
    "int",
    "integer",
    "intersect",
    "interval",
    "into",
    "is",
    "isnull",
    "join",
    "json",
    "json_array",
    "json_arrayagg",
    "json_exists",
    "json_object",
    "json_objectagg",
    "json_query",
    "json_scalar",
    "json_serialize",
    "json_table",
    "json_value",
    "lateral",
    "leading",
    "least",
    "left",
    "like",
    "limit",
    "localtime",
    "localtimestamp",
    "merge_action",
    "national",
    "natural",
    "nchar",
    "none",
    "normalize",
    "not",
    "notnull",
    "null",
    "nullif",
    "numeric",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "out",
    "outer",
    "overlaps",
    "overlay",
    "placing",
    "position",
    "precision",
    "primary",
    "real",
    "references",
    "returning",
    "right",
    "row",
    "select",
    "session_user",
    "setof",
    "similar",
    "smallint",
    "some",
    "substring",
    "symmetric",
    "system_user",
    "table",
    "tablesample",
    "then",
    "time",
    "timestamp",
    "to",
    "trailing",
    "treat",
    "trim",
    "true",
    "union",
    "unique",
    "user",
    "using",
    "values",
    "varchar",
    "variadic",
    "verbose",
    "when",
    "where",
    "window",
    "with",
    "xmlattributes",
    "xmlconcat",
    "xmlelement",
    "xmlexists",
    "xmlforest",
    "xmlnamespaces",
    "xmlparse",
    "xmlpi",
    "xmlroot",
    "xmlserialize",
    "xmltable",
];
/// An unquoted identifier `parse_ident` reads: a letter, underscore or non-ASCII character, then those, digits and dollar signs.
pub const IDENTIFIER_WORD: &str = "[A-Za-z_\\x{80}-\\x{10FFFF}][A-Za-z0-9_$\\x{80}-\\x{10FFFF}]*";
/// Unquoted identifiers joined by dots, each with the spaces PostgreSQL's scanner skips around it, as an RE2 pattern.
pub const DOTTED_IDENTIFIERS: &str = "[\\t\\n\\v\\f\\r ]*[A-Za-z_\\x{80}-\\x{10FFFF}][A-Za-z0-9_$\\x{80}-\\x{10FFFF}]*[\\t\\n\\v\\f\\r ]*(?:\\.[\\t\\n\\v\\f\\r ]*[A-Za-z_\\x{80}-\\x{10FFFF}][A-Za-z0-9_$\\x{80}-\\x{10FFFF}]*[\\t\\n\\v\\f\\r ]*)*";
/// The characters PostgreSQL's scanner reads as space around an identifier.
pub const SCANNER_SPACES: &[char] = &[' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];
/// The error `parse_ident` raises for text that is no qualified identifier, after the rejected-argument fragment.
pub const INVALID_IDENTIFIER_ERROR: &str = "string is not a valid identifier";
/// The error `parse_ident` of a column raises for a double quote, whose quoted identifiers no rule reads.
pub const UNREAD_IDENTIFIER_ERROR: &str = "no rule reads a quoted identifier";
/// The most characters `lpad` and `rpad` return, as PostgreSQL's worst case of 4 bytes a character fits its allocation limit.
pub const MAX_PADDED_LENGTH: i64 = 268_435_454;
/// The most bytes `repeat` returns within PostgreSQL's allocation limit.
pub const MAX_REPEATED_BYTES: i64 = 1_073_741_819;
/// The largest Unicode code point.
pub const MAX_CODE_POINT: i64 = 0x10_FFFF;
/// The first UTF-16 surrogate, which no UTF-8 text holds.
pub const FIRST_SURROGATE: i64 = 0xD800;
/// The last UTF-16 surrogate.
pub const LAST_SURROGATE: i64 = 0xDFFF;
/// The most bytes a `name` holds: NAMEDATALEN less its terminator.
pub const MAX_NAME_BYTES: usize = 63;
/// The mask of an `integer`'s 32 bits, which `to_hex`, `to_oct` and `to_bin` write in two's complement.
pub const INTEGER_BITS_MASK: &str = "4294967295";
/// The mask of a `bigint`'s 64 bits.
pub const BIGINT_BITS_MASK: &str = "18446744073709551615";
/// The hex digits of a byte.
pub const BYTE_HEX_DIGITS: i64 = 2;
/// The bits of a byte.
pub const BYTE_BITS: i64 = 8;
/// The characters a line of PostgreSQL's base64 output holds before its newline.
pub const BASE64_LINE: usize = 76;
/// The most repetitions a bound in a PostgreSQL regular expression takes, RE_DUP_MAX.
pub const MAX_REGEX_BOUND: u32 = 255;
/// The longest `character(n)` a string literal is padded to at convert time; a longer one pads in DuckDB.
pub const MAX_FOLDED_LENGTH: u32 = 1000;
/// Hex `bytea` input text: `\x` and pairs of hex digits, the one spelling DuckDB's `unhex` reads alike.
pub const HEX_BYTEA_TEXT: &str = r"\\x([0-9a-fA-F]{2})*";
/// Hex text `decode` reads without whitespace, which PostgreSQL skips between pairs.
pub const PLAIN_HEX_TEXT: &str = "([0-9a-fA-F]{2})*";
/// Text `decode` may read as hex, whitespace included.
pub const HEX_TEXT_CHARACTERS: &str = r"[0-9a-fA-F \t\n\r]*";
/// Base64 text in groups of four with its padding, the one spelling DuckDB's `from_base64` reads alike.
pub const PLAIN_BASE64_TEXT: &str = "([A-Za-z0-9+/]{4})*([A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?";
/// Text `decode` may read as base64: its alphabet, padding and whitespace.
pub const BASE64_TEXT_CHARACTERS: &str = r"[A-Za-z0-9+/= \t\n\r]*";
/// The hex digits of bytes `encode(x, 'escape')` writes as they are: 0x01 to 0x7F but the backslash.
pub const UNESCAPED_BYTES: &str = "(0[1-9A-F]|[1-4][0-9A-F]|5[0-9ABD-F]|[67][0-9A-F])*";
/// The characters a pattern a match test reads may not hold: RE2 reads backslash escapes, brackets and bounds unlike ARE.
pub const UNMATCHED_REGEX_CHARACTERS: &[char] = &['\\', '[', '{'];
/// The start of an ARE group with options or a lookahead, which RE2 reads otherwise.
pub const REGEX_GROUP_OPTIONS: &str = "(?";
/// [`UNMATCHED_REGEX_CHARACTERS`], [`REGEX_GROUP_OPTIONS`], a quantified `^` or `$` and [`ARE_DIRECTOR`] as an RE2 test of a pattern a column holds.
pub const UNMATCHED_REGEX_TEST: &str = r"[\\\[{]|\(\?|[\^$][*+?]|^\*\*\*";
/// The prefix of an ARE director, `***=` or `***:`, which RE2 reads as repetitions.
pub const ARE_DIRECTOR: &str = "***";
/// The characters that make a pattern more than text, `.`, `^`, `$`, `%` and `_`: a rule reads neither SIMILAR TO nor a regular expression it extracts with holding one.
pub const PATTERN_OPERATOR_CHARACTERS: &[char] =
    &['\\', '[', ']', '{', '}', '(', ')', '|', '*', '+', '?'];
/// [`PATTERN_OPERATOR_CHARACTERS`] as an RE2 test of a pattern a column holds.
pub const PATTERN_OPERATOR_TEST: &str = r"[\\\[\]{}()|*+?]";
/// The option RE2 needs for `.` to match a newline, as it does in PostgreSQL's ARE.
pub const DOT_MATCHES_NEWLINE: &str = "(?s)";
/// The collations that compare as the database's C collation does.
pub const C_COLLATIONS: &[&str] = &["C", "POSIX", "default"];
/// The one normal form DuckDB computes, which `normalize` and `IS NORMALIZED` take by default.
pub const NFC_FORM: &str = "NFC";
/// The text functions [`STRING_FUNCTION_RULE`] converts.
pub const STRING_FUNCTIONS: &[&str] = &[
    "lower",
    "casefold",
    "upper",
    "initcap",
    "length",
    "char_length",
    "character_length",
    "octet_length",
    "bit_length",
    "ascii",
    "chr",
    "btrim",
    "trim",
    "ltrim",
    "rtrim",
    "left",
    "right",
    "lpad",
    "rpad",
    "repeat",
    "replace",
    "translate",
    "reverse",
    "strpos",
    "position",
    "starts_with",
    "split_part",
    "substr",
    "substring",
    "overlay",
    "concat",
    "concat_ws",
    "md5",
    "to_hex",
    "to_oct",
    "to_bin",
    "format",
    "quote_literal",
    "quote_nullable",
    "normalize",
    "is_normalized",
    "unistr",
    "quote_ident",
    "parse_ident",
    "to_ascii",
];
/// The functions only `bytea` has, or whose `bytea` form is the only one besides a bit string's.
pub const BYTEA_FUNCTIONS: &[&str] = &[
    "get_byte",
    "set_byte",
    "get_bit",
    "set_bit",
    "encode",
    "decode",
    "bit_count",
    "sha256",
    "crc32",
    "crc32c",
];
/// The reflected polynomial of CRC-32 (ISO-HDLC), 0xEDB88320, which crc32 divides by.
pub const CRC32_POLYNOMIAL: &str = "3988292384";
/// The reflected polynomial of CRC-32C (Castagnoli), 0x82F63B78, which crc32c divides by.
pub const CRC32C_POLYNOMIAL: &str = "2197175160";
/// The functions converting between text and an encoding's bytes.
pub const ENCODING_FUNCTIONS: &[&str] = &["convert_from", "convert_to", "convert"];
/// The names PostgreSQL reads as UTF8 once case and everything but letters and digits are dropped.
pub const UTF8_NAMES: &[&str] = &["utf8", "unicode"];
/// The names PostgreSQL reads as LATIN1, as [`UTF8_NAMES`].
pub const LATIN1_NAMES: &[&str] = &["latin1", "iso88591"];
/// The error bytes an encoding does not read raise after the rejected-argument fragment, SQLSTATE 22021 in PostgreSQL.
pub const INVALID_BYTES_ERROR: &str = "invalid byte sequence for encoding";
/// The error a character LATIN1 has no byte for raises after the rejected-argument fragment, SQLSTATE 22P05 in PostgreSQL.
pub const UNMAPPED_CHARACTER_ERROR: &str = "character has no equivalent in encoding LATIN1";
/// The error a column naming an encoding other than UTF8 or LATIN1 raises.
pub const UNREAD_ENCODING_ERROR: &str = "no rule converts this encoding, only UTF8 and LATIN1";
/// The functions text and `bytea` both have, read as `bytea` when an argument is one.
pub const SHARED_BYTEA_FUNCTIONS: &[&str] = &[
    "length",
    "octet_length",
    "bit_length",
    "btrim",
    "trim",
    "ltrim",
    "rtrim",
    "md5",
    "position",
    "substr",
    "substring",
    "overlay",
    "reverse",
];
/// The regular expression and text-splitting functions [`PATTERN_RULE`] converts as scalars.
pub const REGEX_FUNCTIONS: &[&str] = &[
    "regexp_match",
    "regexp_split_to_array",
    "string_to_array",
    "regexp_like",
    "regexp_count",
    "regexp_instr",
    "regexp_substr",
    "regexp_replace",
];
/// The most arguments PostgreSQL takes for each regular expression function, and for `substring(x from p)`.
pub const REGEX_ARITY: &[(&str, usize)] = &[
    ("regexp_like", 3),
    ("regexp_count", 4),
    ("regexp_instr", 7),
    ("regexp_substr", 6),
    ("regexp_replace", 6),
    ("regexp_match", 3),
    ("regexp_matches", 3),
    ("regexp_split_to_array", 3),
    ("regexp_split_to_table", 3),
    ("string_to_array", 3),
    ("string_to_table", 3),
    ("substring", 3),
];
/// The set-returning forms of [`REGEX_FUNCTIONS`]' lists, and the list each unnests.
pub const SPLIT_SETS: &[(&str, &str)] = &[
    ("regexp_matches", "regexp_match"),
    ("regexp_split_to_table", "regexp_split_to_array"),
    ("string_to_table", "string_to_array"),
];
/// The error `substring(x SIMILAR p ESCAPE e)` raises after the rejected-argument fragment for an escape of more than one character.
pub const INVALID_ESCAPE_ERROR: &str = "invalid escape string";
/// The anchors a pattern splitting text may not hold: RE2 splits at an empty match where `^` or `$` stands, which PostgreSQL skips.
pub const SPLIT_ANCHORS: &[char] = &['^', '$'];
/// [`PATTERN_OPERATOR_TEST`] with [`SPLIT_ANCHORS`], as an RE2 test of a splitting pattern a column holds.
pub const SPLIT_PATTERN_TEST: &str = r"[\\\[\]{}()|*+?^$]";
/// The operators that match a regular expression or a prefix.
pub const PATTERN_OPERATORS: &[&str] = &["~", "~*", "!~", "!~*", "^@"];
/// The most levels deep a statement may nest before conversion refuses it.
pub const MAX_TREE_DEPTH: usize = 128;
/// The most digits a decimal DuckDB holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// The most significant digits a decimal has for DuckDB to cast it to DOUBLE by one exact division.
pub const DOUBLE_EXACT_DIGITS: usize = 15;

/// The error a DOUBLE operation raises for a finite result too large, as PostgreSQL's message reads.
pub const FLOAT_OVERFLOW_ERROR: &str = "value out of range: overflow";
/// The error a DOUBLE operation raises for a nonzero result too small, as PostgreSQL's message reads.
pub const FLOAT_UNDERFLOW_ERROR: &str = "value out of range: underflow";
/// The error a division by zero raises, which DuckDB's own messages also start with.
pub const DIVISION_ERROR: &str = "Division by zero";
/// The digits after the point every exact quotient and root is held at: PostgreSQL keeps 16 significant digits, so a value from 10^-4 up to 10^18 fits DECIMAL(38, 20) at the scale it chooses.
pub const HELD_SCALE: u8 = 20;
/// The divergence raised where an exact quotient or root needs more digits than DECIMAL(38, HELD_SCALE) holds.
pub const NUMERIC_DIGITS_DIVERGENCE: &str = "numeric_digits";
/// A run of the characters PostgreSQL's input functions skip at either end, C's `isspace`, as an RE2 class.
pub const INPUT_SPACE: &str = r"[ \t\n\x0B\f\r]*";
/// Text both engines read as the same integer: a sign and at most 38 significant digits.
pub const PLAIN_INTEGER_TEXT: &str = "[+-]?0*[0-9]{1,38}";
/// Every integer spelling PostgreSQL may accept beyond plain digits, written loosely so no accepted text falls outside it.
pub const INTEGER_SPELLINGS: &str = "[+-]?(0[xXoObB][0-9a-fA-F_]+|[0-9][0-9_]*)";
/// What a raise for text PostgreSQL reads as no integer says after the text-not-a-number fragment.
pub const INTEGER_TEXT_ERROR: &str = "the text is no integer PostgreSQL reads";
/// The error integer text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_INTEGER_ERROR: &str = "no rule reads this text as PostgreSQL reads an integer";
/// PostgreSQL's numeric input, case aside, between blanks: `NaN`; or a sign, then an infinity, a hexadecimal, octal or binary integer, or decimal digits with a point and an exponent, digits grouped by single underscores. Its groups name each part; text it does not match leaves every group empty.
pub const NUMERIC_TEXT: &str = r"(?i)^[ \t\n\x0B\f\r]*(?:(nan)|([+-]?)(?:(inf|infinity)|0x((?:_?[0-9a-f])+)|0o((?:_?[0-7])+)|0b((?:_?[01])+)|([0-9]+(?:_[0-9]+)*)?(?:\.([0-9]+(?:_[0-9]+)*)?)?(?:e([+-]?[0-9]+(?:_[0-9]+)*))?))[ \t\n\x0B\f\r]*$";
/// The start of decimal numeric text up to its exponent's digits, which PostgreSQL reads before any text after them: an exponent past its limit overflows even where the text goes on to be malformed.
pub const NUMERIC_EXPONENT_PREFIX: &str = r"(?i)^[ \t\n\x0B\f\r]*[+-]?(?:[0-9]+(?:_[0-9]+)*(?:\.(?:[0-9]+(?:_[0-9]+)*)?)?|\.[0-9]+(?:_[0-9]+)*)e[+-]?([0-9]+(?:_[0-9]+)*)";
/// The names of `NUMERIC_TEXT`'s groups, in order.
pub const NUMERIC_TEXT_GROUPS: &str =
    "['nan', 'sign', 'inf', 'hex', 'oct', 'bin', 'int', 'frac', 'exp']";
/// The digits after the point of the decimal unconstrained numeric text is read as, and the digits before it.
pub const NUMERIC_TEXT_SCALE: usize = 18;
pub const NUMERIC_TEXT_WHOLE: usize = 20;
/// PostgreSQL's largest exponent of numeric text, past which it raises an overflow, and the decimal places of the most and least significant digit its numeric holds.
pub const NUMERIC_EXPONENT_LIMIT: i64 = 1_073_741_823;
pub const NUMERIC_TOP_PLACE: i64 = 131_072;
/// The most digits after the point PostgreSQL's numeric holds.
pub const NUMERIC_SCALE_LIMIT: i64 = 16_383;
/// The divergence unconstrained numeric text relies on: a value no DuckDB DECIMAL(38,18) holds exactly, which the converted SQL raises for.
pub const NUMERIC_TEXT_DIVERGENCE: &str = "numeric_text";
/// The construct whose guard raises for it.
pub const NUMERIC_TEXT_CONSTRUCT: &str = "cast:DECIMAL";
/// What the guard says after its divergence's tag.
pub const NUMERIC_TEXT_RANGE_ERROR: &str = "PostgreSQL reads this text as NaN, an infinity or a numeric no DuckDB DECIMAL(38,18) holds exactly";
/// Text both engines read as the same float, both rounding correctly: a sign, digits with at most one point, and an exponent.
pub const PLAIN_FLOAT_TEXT: &str = r"[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]{1,4})?";
/// The special float spellings PostgreSQL and DuckDB both read alike.
pub const SPECIAL_FLOAT_TEXT: &str = "NaN|Infinity|-Infinity";
/// Every float spelling PostgreSQL may accept beyond those, written loosely: C's `strtod` also reads hex and NaN payloads.
pub const FLOAT_SPELLINGS: &str = r"[+-]?(([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?|0[xX][0-9a-fA-F]*\.?[0-9a-fA-F]*([pP][+-]?[0-9]+)?|(?i:nan|inf|infinity)(\([0-9A-Za-z_]*\))?)";
/// What a raise for text PostgreSQL reads as no float says after the text-not-a-number fragment.
pub const FLOAT_TEXT_ERROR: &str = "the text is no float PostgreSQL reads";
/// The error float text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_FLOAT_ERROR: &str = "no rule reads this text as PostgreSQL reads a float";
/// The spellings of TRUE PostgreSQL's boolean input reads, lowered, and the shortest prefix of each it takes.
pub const TRUE_TEXTS: &[(&str, usize)] = &[("true", 1), ("yes", 1), ("on", 2), ("1", 1)];
/// The spellings of FALSE PostgreSQL's boolean input reads, lowered, and the shortest prefix of each it takes.
pub const FALSE_TEXTS: &[(&str, usize)] = &[("false", 1), ("no", 1), ("off", 2), ("0", 1)];
/// The error text cast to BOOLEAN raises when PostgreSQL reads no boolean from it; it names the cast to BOOL.
pub const BOOLEAN_TEXT_ERROR: &str = "the text cast to BOOL is no boolean PostgreSQL reads";
/// A UUID in the one spelling both engines read alike: 32 hex digits in groups of 8-4-4-4-12.
pub const PLAIN_UUID_TEXT: &str =
    "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";
/// Every UUID spelling PostgreSQL may accept beyond that: hex digits in braces, a hyphen after any group of four.
pub const UUID_SPELLINGS: &str = r"\{?[0-9a-fA-F]{4}(-?[0-9a-fA-F]{4}){7}\}?";
/// The hex digits of a UUID.
pub const UUID_HEX_DIGITS: usize = 32;
/// What a raise for text PostgreSQL reads as no UUID says after the rejected-argument fragment.
pub const UUID_TEXT_ERROR: &str = "the text is no UUID PostgreSQL reads";
/// The error UUID text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_UUID_ERROR: &str = "no rule reads this text as PostgreSQL reads a UUID";
/// A date both engines read alike, `YYYY-MM-DD` from the year 0001, or an infinity; DuckDB raises for a field out of range as PostgreSQL does.
pub const PLAIN_DATE_TEXT: &str =
    "(000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})-[0-9]{2}-[0-9]{2}|-?infinity";
/// A timestamp both engines read alike, its clock before 24:00 to the microsecond, or an infinity; a date field out of range reads as no value.
pub const PLAIN_TIMESTAMP_TEXT: &str = r"(000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})-[0-9]{2}-[0-9]{2} ([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9](\.[0-9]{1,6})?)?|-?infinity";
/// A timestamp with an optional UTC offset both engines read alike, or an infinity.
pub const PLAIN_TIMESTAMPTZ_TEXT: &str = r"(000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})-[0-9]{2}-[0-9]{2} ([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9](\.[0-9]{1,6})?)?([+-](0[0-9]|1[0-5])(:[0-5][0-9])?)?|-?infinity";
/// A time both engines read alike, before 24:00 to the microsecond, or the end of the day.
pub const PLAIN_TIME_TEXT: &str =
    r"([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9](\.[0-9]{1,6})?)?|24:00(:00(\.0{1,6})?)?";
/// An interval both engines read alike once its `+` signs are dropped: PostgreSQL's own output text, each part once and in order, its years short of overflowing the months.
pub const PLAIN_INTERVAL_TEXT: &str = r"[+-]?(178[0-8][0-9]{5}|17[0-7][0-9]{6}|1[0-6][0-9]{7}|[0-9]{1,8}) years?( [+-]?[0-9]{1,2} mons?)?( [+-]?[0-9]{1,9} days?)?( [+-]?[0-9]{1,9}:[0-5][0-9]:[0-5][0-9](\.[0-9]{1,6})?)?|[+-]?[0-9]{1,2} mons?( [+-]?[0-9]{1,9} days?)?( [+-]?[0-9]{1,9}:[0-5][0-9]:[0-5][0-9](\.[0-9]{1,6})?)?|[+-]?[0-9]{1,9} days?( [+-]?[0-9]{1,9}:[0-5][0-9]:[0-5][0-9](\.[0-9]{1,6})?)?|[+-]?[0-9]{1,9}:[0-5][0-9]:[0-5][0-9](\.[0-9]{1,6})?|0";
/// Text PostgreSQL may read as an ISO 8601 interval, which only begins `P`.
pub const ISO_INTERVAL_TEXT: &str = "^P[-+.0-9T]";
/// The words PostgreSQL's interval input takes, or skips, cut to its ten-letter tokens; any other last word with no number after it is rejected.
pub const INTERVAL_WORDS: &str = "(|ago|at|on|infinity|c|cent|centur(y|ies)|d|days?|dec(ades?|s)?|dow|doy|h|hours?|hrs?|isodow|isoyear|j|jd|julian|m|mm|microsecon|mils?|millenni(a|um)|millisecon|min(s|utes?)?|mons?|months?|ms(ecs?|econds)?|qtr|quarter|s|sec(s|onds?)?|timezone|us(ecs?|econds)?|w|weeks?|y|years?|yrs?)";
/// The letter words of PostgreSQL 18's `datetktbl`, before which `ParseDateTime` ends a field at a digit.
pub const DATE_TOKENS: &[&str] = &[
    "ad",
    "allballs",
    "am",
    "apr",
    "april",
    "at",
    "aug",
    "august",
    "bc",
    "d",
    "dec",
    "december",
    "dow",
    "doy",
    "dst",
    "epoch",
    "feb",
    "february",
    "fri",
    "friday",
    "h",
    "infinity",
    "isodow",
    "isoyear",
    "j",
    "jan",
    "january",
    "jd",
    "jul",
    "julian",
    "july",
    "jun",
    "june",
    "m",
    "mar",
    "march",
    "may",
    "mm",
    "mon",
    "monday",
    "nov",
    "november",
    "now",
    "oct",
    "october",
    "on",
    "pm",
    "s",
    "sat",
    "saturday",
    "sep",
    "sept",
    "september",
    "sun",
    "sunday",
    "t",
    "thu",
    "thur",
    "thurs",
    "thursday",
    "today",
    "tomorrow",
    "tue",
    "tues",
    "tuesday",
    "wed",
    "wednesday",
    "weds",
    "y",
    "yesterday",
];
/// What text PostgreSQL rejects as an interval raises after the rejected-argument fragment.
pub const INTERVAL_TEXT_ERROR: &str = "invalid input syntax for type interval";
/// The error an interval beyond PostgreSQL's raises, an overflow, as PostgreSQL's message reads.
pub const INTERVAL_RANGE_ERROR: &str = "interval out of range";
/// The days PostgreSQL counts in a month when it spreads a fraction of months over days.
pub const DAYS_PER_MONTH: i64 = 30;
/// The seconds in a day, over which PostgreSQL spreads a fraction of days.
pub const SECONDS_PER_DAY: i64 = 86_400;
/// The units PostgreSQL's interval tokens name, the tokens its own table holds cut to ten letters: every function reads these.
pub const DELTA_UNITS: &[(DateUnit, &[&str])] = &[
    (
        DateUnit::Microseconds,
        &["microsecon", "us", "usec", "useconds", "usecs"],
    ),
    (
        DateUnit::Milliseconds,
        &["millisecon", "ms", "msec", "mseconds", "msecs"],
    ),
    (DateUnit::Second, &["s", "sec", "second", "seconds", "secs"]),
    (DateUnit::Minute, &["m", "min", "mins", "minute", "minutes"]),
    (DateUnit::Hour, &["h", "hour", "hours", "hr", "hrs"]),
    (DateUnit::Day, &["d", "day", "days"]),
    (DateUnit::Week, &["w", "week", "weeks"]),
    (DateUnit::Month, &["mon", "mons", "month", "months"]),
    (DateUnit::Quarter, &["qtr", "quarter"]),
    (DateUnit::Year, &["y", "year", "years", "yr", "yrs"]),
    (DateUnit::Decade, &["dec", "decade", "decades", "decs"]),
    (DateUnit::Century, &["c", "cent", "centuries", "century"]),
    (
        DateUnit::Millennium,
        &["mil", "millennia", "millennium", "mils"],
    ),
];
/// The units of PostgreSQL's date tokens, which `extract` and `date_part` also read and `date_trunc` does not.
pub const SPECIAL_UNITS: &[(DateUnit, &[&str])] = &[
    (DateUnit::Minute, &["mm"]),
    (DateUnit::Isoyear, &["isoyear"]),
    (DateUnit::Dow, &["dow"]),
    (DateUnit::Isodow, &["isodow"]),
    (DateUnit::Doy, &["doy"]),
    (DateUnit::Epoch, &["epoch"]),
];
/// Interval tokens PostgreSQL reads as units no rule converts: the time zone's.
pub const UNREAD_DELTA_UNITS: &[&str] = &["timezone", "timezone_h", "timezone_m"];
/// The zone fields of a `time with time zone` by the tokens PostgreSQL reads them as, and DuckDB's names for them, which give the same seconds, hours and minutes of its offset.
pub const TIME_ZONE_FIELDS: &[(&str, &str)] = &[
    ("timezone", "timezone"),
    ("timezone_h", "timezone_hour"),
    ("timezone_m", "timezone_minute"),
];
/// Date tokens PostgreSQL reads as units or reserved words no rule converts: the Julian day and the special values.
pub const UNREAD_SPECIAL_UNITS: &[&str] = &[
    "j",
    "jd",
    "julian",
    "infinity",
    "-infinity",
    "+infinity",
    "allballs",
    "now",
    "today",
    "tomorrow",
    "yesterday",
];
/// The letters PostgreSQL compares of a unit.
pub const UNIT_TOKEN_LENGTH: usize = 10;
/// What a unit PostgreSQL does not recognize raises after the rejected-argument fragment.
pub const UNIT_ERROR: &str = "unit not recognized";
/// The error a unit raises that PostgreSQL reads and no rule converts.
pub const UNREAD_UNIT_ERROR: &str = "no rule reads this unit as PostgreSQL reads it";
/// The divergence `pg_size_bytes` of a column relies on: a size written with an exponent, which PostgreSQL reads through `numeric` input and the converted SQL raises on.
pub const SIZE_EXPONENT_DIVERGENCE: &str = "size_exponent";
/// The construct the `size_exponent` divergence names.
pub const SIZE_EXPONENT_CONSTRUCT: &str = "fn:PG_SIZE_BYTES";
/// The divergence `extract` of a rising field relies on: an infinite timestamp's field is a numeric infinity, which DuckDB's DECIMAL cannot hold.
pub const NUMERIC_INFINITY_DIVERGENCE: &str = "numeric_infinity";
/// What the guard `extract` of a rising field raises for an infinite timestamp says after its divergence's tag.
pub const INFINITE_FIELD_ERROR: &str = "PostgreSQL gives a numeric infinity for this field of an infinite timestamp, which no DuckDB DECIMAL holds";
/// The construct the numeric-infinity divergence is relied on for.
pub const NUMERIC_INFINITY_CONSTRUCT: &str = "fn:EXTRACT";
/// The divergence `interval * float8` of a float column relies on: an infinite factor, of which PostgreSQL makes an infinite interval, or raises for a zero interval, and DuckDB holds none.
pub const INFINITE_INTERVAL_DIVERGENCE: &str = "infinite_interval";
/// The construct the infinite-interval divergence is relied on for: `*` beside an interval.
pub const INFINITE_INTERVAL_CONSTRUCT: &str = "syntax:datetime_star";
/// What the guard of an infinite factor raises after its divergence's tag.
pub const INFINITE_FACTOR_ERROR: &str =
    "PostgreSQL makes an infinite interval of an infinite factor, which no DuckDB interval holds";
/// The guard `age` raises for an infinite date or timestamp, whose infinite interval DuckDB cannot hold.
pub const INFINITE_AGE_ERROR: &str =
    "no rule holds the infinite interval age gives an infinite timestamp";
/// The error a `date_bin` stride of no length raises after the rejected-argument fragment, as PostgreSQL's message reads.
pub const STRIDE_ERROR: &str = "stride must be greater than zero";
/// The error a `date_bin` stride with months raises, which PostgreSQL does not bin into.
pub const MONTH_STRIDE_ERROR: &str =
    "timestamps cannot be binned into intervals containing months or years";
/// The error an infinite `date_bin` origin raises, an overflow, as PostgreSQL's message reads.
pub const ORIGIN_RANGE_ERROR: &str = "origin out of range";
/// The error `to_timestamp` of NaN raises after the rejected-argument fragment, as PostgreSQL's message reads.
pub const NAN_TIMESTAMP_ERROR: &str = "timestamp cannot be NaN";
/// The seconds since 1970 of PostgreSQL's first timestamp and of the end of its last day, which `to_timestamp` takes.
pub const EPOCH_SECONDS_RANGE: (i64, i64) = (-210_866_803_200, 9_224_318_016_000);
/// The seconds from 1970 to 2000, PostgreSQL's epoch, from which `to_timestamp` rounds.
pub const POSTGRES_EPOCH_SECONDS: i64 = 946_684_800;
/// The function PostgreSQL's parser makes of `x AT LOCAL`, always qualified.
pub const AT_LOCAL_FUNCTION: &str = "pg_catalog.timezone";
/// The time zone names both engines read alike: UTC and a region's names from the time zone database, `Area/Place`.
pub const ZONE_NAME_TEXT: &str = "UTC|[A-Z][a-z]+(/[A-Z][A-Za-z_]+)+";
/// The error `justify_interval` raises where PostgreSQL's carried days pass a 32-bit field, which it wraps without a check.
pub const UNREAD_DAYS_ERROR: &str = "no rule reads days that PostgreSQL wraps past a 32-bit field";
/// The error a time zone name raises that no rule shows both engines read alike.
pub const UNREAD_ZONE_ERROR: &str = "no rule reads this time zone name as PostgreSQL reads it";
/// The error date and time text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_DATETIME_ERROR: &str =
    "no rule reads this text as PostgreSQL reads a date or time";
/// The error a date's fields raise where PostgreSQL rejects them, read as malformed date text.
pub const DATE_FIELD_ERROR: &str =
    "date field value out of range: PostgreSQL rejects these fields of a date";
/// The error a time's fields raise where PostgreSQL rejects them, read as malformed time text.
pub const TIME_FIELD_ERROR: &str =
    "PostgreSQL rejects these fields of a time, so no value converts to TIME";
/// The error a date beyond PostgreSQL's dates raises, an overflow.
pub const DATE_RANGE_ERROR: &str = "date out of range: PostgreSQL holds no such date";
/// The error a timestamp before PostgreSQL's first raises, an overflow.
pub const TIMESTAMP_RANGE_ERROR: &str =
    "timestamp out of range: PostgreSQL holds no such timestamp";
/// The error a timestamp PostgreSQL holds past DuckDB's last raises: DuckDB ends in 294247, PostgreSQL in 294276.
pub const UNREAD_STAMP_ERROR: &str =
    "no rule reads timestamps later than DuckDB holds, which PostgreSQL holds";
/// More months and days than PostgreSQL's timestamps span (3,587,869 months, 109,203,529 days in a shifted zone): a shift by more leaves its range from anywhere.
pub const TIMESTAMP_SPAN_MONTHS: i64 = 3_587_880;
pub const TIMESTAMP_SPAN_DAYS: i64 = 109_203_540;
/// The digits of each field of a clock written `HH:MM[:SS]`, and how many fields it has.
pub const CLOCK_FIELD_DIGITS: usize = 2;
pub const CLOCK_MIN_FIELDS: usize = 2;
pub const CLOCK_MAX_FIELDS: usize = 3;
/// The most fraction digits of a second PostgreSQL keeps.
pub const MICROSECOND_DIGITS: usize = 6;
/// The hours of a day, minutes of an hour and seconds of a minute, as a clock's fields count them.
pub const HOURS_PER_DAY: u32 = 24;
/// The most hours of a UTC offset PostgreSQL reads, up to 15:59:59.
pub const MAX_OFFSET_HOURS: u32 = 15;
/// The UTC offset ending a DuckDB TIMETZ's text, such as `+05:30`.
pub const OFFSET_TEXT: &str = "[+-][0-9:]+$";
pub const MINUTES_PER_HOUR: u32 = 60;
pub const SECONDS_PER_MINUTE: u32 = 60;
/// The zone name both engines read as UTC.
pub const UTC_ZONE: &str = "UTC";
/// The area of zones PostgreSQL's SHOW writes as set and the session probe reads on DuckDB as `UTC`.
pub const ETC_ZONE_AREA: &str = "Etc/";
/// The function setting a session setting from a query.
pub const SETTING_FUNCTION: &str = "set_config";
/// Why a zone change inside a transaction is refused.
pub const ZONE_IN_TRANSACTION: &str =
    "a zone changed inside a transaction goes back on ROLLBACK in PostgreSQL and stays in DuckDB";
/// PostgreSQL's timestamp epoch, 2000-01-01 00:00:00 UTC: rounding to a precision takes a value exactly on the half away from it, up after it and down before it.
pub const POSTGRES_EPOCH_TEXT: &str = "2000-01-01 00:00:00";
/// The first and last years whose every timestamp, in any zone, lies on one side of PostgreSQL's epoch: before it up to the first, after it from the last.
pub const EPOCH_SIDE_YEARS: (u32, u32) = (1998, 2001);
/// The clock function that reads the statement's start: DuckDB's `now()` only while each statement commits alone.
pub const STATEMENT_CLOCK_FUNCTION: &str = "statement_timestamp";
/// The fields `make_interval` takes, and the position of its seconds, the one double.
pub const MAKE_INTERVAL_FIELDS: usize = 7;
pub const SECONDS_FIELD: usize = 6;
/// The last year DuckDB holds whole, and the last whole second since 1970 before DuckDB's last timestamp.
pub const DUCKDB_LAST_YEAR: i64 = 294_246;
pub const DUCKDB_LAST_EPOCH_SECONDS: i64 = 9_223_372_036_854;
/// PostgreSQL's first date, the start of the Julian days, and its last, as DuckDB literals.
pub const DATE_RANGE: (&str, &str) = ("DATE '4714-11-24 (BC)'", "DATE '5874897-12-31'");
/// PostgreSQL's first timestamp, 4714-11-24 00:00 BC, in microseconds since 1970; DuckDB's last comes before PostgreSQL's.
pub const MIN_TIMESTAMP_MICROS: i64 = -210_866_803_200_000_000;
/// The PostgreSQL year that DuckDB holds as the year 0, the one before the year 1.
pub const LAST_YEAR_BC: i64 = -1;
/// Microseconds in a second, a minute and a day.
pub const MICROS_PER_SECOND: i64 = 1_000_000;
/// Microseconds in a minute.
pub const MICROS_PER_MINUTE: i64 = 60 * MICROS_PER_SECOND;
/// Microseconds in an hour.
pub const MICROS_PER_HOUR: i64 = 60 * MICROS_PER_MINUTE;
/// Microseconds in a day, the latest time PostgreSQL makes.
pub const MICROS_PER_DAY: i64 = 24 * MICROS_PER_HOUR;
/// The interval units PostgreSQL's input reads, and the months, days and microseconds one of each is.
pub const INTERVAL_UNITS: &[IntervalUnit] = &[
    IntervalUnit {
        names: &["year", "years"],
        months: 12,
        days: 0,
        micros: 0,
    },
    IntervalUnit {
        names: &["mon", "mons", "month", "months"],
        months: 1,
        days: 0,
        micros: 0,
    },
    IntervalUnit {
        names: &["week", "weeks"],
        months: 0,
        days: 7,
        micros: 0,
    },
    IntervalUnit {
        names: &["day", "days"],
        months: 0,
        days: 1,
        micros: 0,
    },
    IntervalUnit {
        names: &["hour", "hours"],
        months: 0,
        days: 0,
        micros: MICROS_PER_HOUR,
    },
    IntervalUnit {
        names: &["min", "mins", "minute", "minutes"],
        months: 0,
        days: 0,
        micros: MICROS_PER_MINUTE,
    },
    IntervalUnit {
        names: &["sec", "secs", "second", "seconds"],
        months: 0,
        days: 0,
        micros: MICROS_PER_SECOND,
    },
];
/// The last units of `INTERVAL_UNITS`, hours, minutes and seconds, which a clock in interval text gives.
pub const CLOCK_UNITS: usize = 3;
/// A part of DuckDB's interval text of -1, which PostgreSQL writes in the plural.
pub const INTERVAL_MINUS_ONE: &str = r"-1 (year|mon|day)\b";
/// A negative part of DuckDB's interval text and the positive part after it, before which PostgreSQL writes a `+`.
pub const INTERVAL_AFTER_NEGATIVE: &str = "(-[0-9]+ [a-z]+) ([0-9])";
/// The length of a date written `YYYY-MM-DD`.
pub const DATE_TEXT_LENGTH: usize = 10;
/// The most digits a literal number may have, written or after its exponent, for a rule to read it.
pub const MAX_LITERAL_DIGITS: usize = 1000;
/// The error a square root of a negative number raises after the rejected-argument fragment, as PostgreSQL's message reads.
pub const NEGATIVE_ROOT_ERROR: &str = "cannot take square root of a negative number";
/// The error `get_bit` and `set_bit` raise after the rejected-argument fragment for an index outside the bit string.
pub const BIT_INDEX_ERROR: &str = "bit index out of valid range";
/// The error `set_bit` raises after the rejected-argument fragment for a new bit other than 0 or 1.
pub const NEW_BIT_ERROR: &str = "new bit must be 0 or 1";
/// The error `overlay` raises after the rejected-argument fragment for a start below 1.
pub const NEGATIVE_SUBSTRING_ERROR: &str = "negative substring length not allowed";
/// The error an `integer` result too large raises, as PostgreSQL's message reads; DuckDB's kinds read it as an overflow.
pub const INTEGER_OVERFLOW_ERROR: &str = "integer out of range";
/// The divergence a cast of text to `bit varying` relies on: empty text is zero bits, which DuckDB's BIT cannot hold.
pub const EMPTY_BITS_DIVERGENCE: &str = "empty_bit_string";
/// What the empty-bit-string guard says after its divergence's tag.
pub const EMPTY_BITS_ERROR: &str =
    "PostgreSQL reads empty text as a bit string of zero bits, which DuckDB's BIT cannot hold";
/// The construct the empty-bit-string divergence is relied on for: the `bit varying` cast target.
pub const EMPTY_BITS_CONSTRUCT: &str = "cast:VARBIT";
/// The error text cast to a bit string raises when it holds anything but binary digits, which no rule reads.
pub const UNREAD_BITS_ERROR: &str = "no rule reads this text as PostgreSQL reads a bit string";
/// The largest `n` whose factorial a 38-digit decimal holds.
pub const MAX_EXACT_FACTORIAL: i64 = 33;
/// The largest `n` whose factorial PostgreSQL's `numeric` holds; above it `factorial` raises an overflow.
pub const MAX_FACTORIAL: i64 = 32177;
/// The error `factorial` of a negative number raises, an overflow (SQLSTATE 22003) in PostgreSQL.
pub const NEGATIVE_FACTORIAL_ERROR: &str =
    "value out of range: factorial of a negative number is undefined";
/// The error a `numeric` result too large for PostgreSQL raises.
pub const NUMERIC_OVERFLOW_ERROR: &str = "value out of range: value overflows numeric format";
/// The guard `factorial` raises where PostgreSQL returns more digits than a 38-digit decimal holds.
pub const UNREAD_FACTORIAL_ERROR: &str =
    "no rule computes a factorial above 33!, which needs more than 38 digits";
/// The digits of a UUID's text where its version and its variant are, counted from 1.
pub const UUID_VERSION_DIGIT: usize = 15;
/// See [`UUID_VERSION_DIGIT`].
pub const UUID_VARIANT_DIGIT: usize = 20;
/// The microseconds from the Gregorian calendar's start, 1582-10-15, to 1970-01-01, where a version 1 UUID's clock counts from.
pub const GREGORIAN_TO_UNIX_MICROS: i64 = 12_219_292_800_000_000;
/// PostgreSQL's `RADIANS_PER_DEGREE`, as the DOUBLE literal it rounds to.
pub const RADIANS_PER_DEGREE: &str = "1.7453292519943295e-2";
/// The bits of [`RADIANS_PER_DEGREE`].
pub const RADIANS_PER_DEGREE_BITS: u64 = 0x3F91_DF46_A252_9D39;
/// The largest angle PostgreSQL's degree sine computes with `sin` rather than `cos` of its complement.
pub const SINE_SWITCH_DEGREES: f64 = 30.0;
/// The largest angle PostgreSQL's degree cosine computes with `cos` rather than `sin` of its complement.
pub const COSINE_SWITCH_DEGREES: f64 = 60.0;
/// The largest value PostgreSQL's degree arcsine computes with `asin` rather than `acos`.
pub const ARCSINE_SWITCH: f64 = 0.5;
/// A quarter turn in degrees, the end of the first quadrant.
pub const QUARTER_TURN: f64 = 90.0;
/// A half turn in degrees.
pub const HALF_TURN: f64 = 180.0;
/// Three quarter turns in degrees.
pub const THREE_QUARTER_TURN: f64 = 270.0;
/// The bound of the domain of `asin`, `acos` and `atanh`, and the least value `acosh` takes.
pub const UNIT_BOUND: f64 = 1.0;
/// The function of the natural logarithm; `log` and `log10` both compute the common one.
pub const NATURAL_LOG_FUNCTION: &str = "ln";
/// The degree arc cosine, the complement of the degree arc sine.
pub const ARC_COSINE_DEGREES_FUNCTION: &str = "acosd";
/// The bits of `sin(30 * RADIANS_PER_DEGREE)`, which PostgreSQL's degree functions compute once with glibc and divide by.
pub const SIN_30_BITS: u64 = 0x3FDF_FFFF_FFFF_FFFF;
/// The bits of `1 - cos(60 * RADIANS_PER_DEGREE)`, as [`SIN_30_BITS`].
pub const ONE_MINUS_COS_60_BITS: u64 = 0x3FDF_FFFF_FFFF_FFFE;
/// The bits of `asin(0.5)`, as [`SIN_30_BITS`].
pub const ASIN_HALF_BITS: u64 = 0x3FE0_C152_382D_7366;
/// The bits of `acos(0.5)`, as [`SIN_30_BITS`].
pub const ACOS_HALF_BITS: u64 = 0x3FF0_C152_382D_7366;
/// The bits of `atan(1)`, as [`SIN_30_BITS`]; `tan 45` and `cot 45`, the other constants, are exactly 1.
pub const ATAN_ONE_BITS: u64 = 0x3FE9_21FB_5444_2D18;
/// The largest constant `gamma` and `lgamma` need no check for: from the smallest positive normal number up to it, both are finite and `gamma` nonzero.
pub const MAX_UNCHECKED_GAMMA: f64 = 171.0;
/// The largest constant whose `exp` is a finite, nonzero, normal number, so it needs no check.
pub const MAX_UNCHECKED_EXP: f64 = 700.0;
/// The error a `float8` function raises for an argument outside its domain, an overflow (SQLSTATE 22003) in PostgreSQL.
pub const INPUT_RANGE_ERROR: &str = "input is out of range";
/// The error `ln`, `log` and `log10` raise after the rejected-argument fragment for zero.
pub const LOG_ZERO_ERROR: &str = "cannot take logarithm of zero";
/// The error `ln`, `log` and `log10` raise after the rejected-argument fragment for a negative number.
pub const LOG_NEGATIVE_ERROR: &str = "cannot take logarithm of a negative number";
/// The error `power` raises after the rejected-argument fragment for zero to a negative power.
pub const ZERO_POWER_ERROR: &str = "zero raised to a negative power is undefined";
/// The error `power` raises after the rejected-argument fragment for a negative number to a fractional power.
pub const COMPLEX_POWER_ERROR: &str =
    "a negative number raised to a non-integer power yields a complex result";
/// The `float8` functions PostgreSQL computes with one C library call or its own degree-based trigonometry.
pub const FLOAT_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "cot", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh",
    "acosh", "atanh", "cbrt", "||/", "exp", "ln", "log", "log10", "gamma", "lgamma", "power",
    "pow", "sind", "cosd", "tand", "cotd", "asind", "acosd", "atand", "atan2d", "erf", "erfc",
];
/// The functions of [`FLOAT_FUNCTIONS`] PostgreSQL also has for `numeric`, computed to its own precision.
pub const NUMERIC_OVERLOADS: &[&str] = &["exp", "ln", "log", "log10", "power", "pow"];
/// The error a pattern raises when no rule shows RE2 or LIKE reads it as PostgreSQL does.
pub const UNREAD_PATTERN_ERROR: &str = "no rule reads this pattern as PostgreSQL reads it";
/// The error `regexp_replace` raises for a backslash in the replacement, whose escapes no rule reads.
pub const UNREAD_REPLACEMENT_ERROR: &str = "no rule reads the escapes of this replacement";
/// The error `decode(x, 'hex')` raises after the rejected-argument fragment for text holding no hex.
pub const HEX_DATA_ERROR: &str = "invalid hexadecimal data";
/// The error `decode(x, 'base64')` raises after the rejected-argument fragment for text outside base64's alphabet.
pub const BASE64_DATA_ERROR: &str = "invalid symbol found while decoding base64 sequence";
/// The error `decode` raises for whitespace or a base64 spelling no rule reads.
pub const UNREAD_DECODE_ERROR: &str = "no rule decodes this text as PostgreSQL does";
/// The error `chr` raises after the rejected-argument fragment for a negative number.
pub const CHARACTER_NUMBER_ERROR: &str = "character number must be positive";
/// The error `chr` raises for zero, a surrogate or a number beyond Unicode, a program limit PostgreSQL's SQLSTATE 54000 names.
pub const CHARACTER_LIMIT_ERROR: &str = "requested character not valid for encoding";
/// The error `lpad`, `rpad` and `repeat` raise for a result beyond PostgreSQL's allocation limit, SQLSTATE 54000.
pub const LENGTH_LIMIT_ERROR: &str = "requested length too large";
/// The error `split_part` raises after the rejected-argument fragment for field 0.
pub const FIELD_POSITION_ERROR: &str = "field position must not be zero";
/// The error `format` raises after the rejected-argument fragment for a specifier it has no argument for.
pub const FORMAT_ARGUMENTS_ERROR: &str = "too few arguments for format()";
/// The error `get_byte`, `set_byte`, `get_bit` and `set_bit` raise after the rejected-argument fragment for an index outside the bytes.
pub const BYTE_INDEX_ERROR: &str = "index out of valid range";
/// The error `encode` raises after the rejected-argument fragment for a format other than hex, base64 and escape.
pub const ENCODING_ERROR: &str = "unrecognized encoding";
/// The error text cast to `bytea` raises when no rule reads it: neither hex nor free of backslashes.
pub const UNREAD_BYTEA_ERROR: &str = "no rule reads this text as PostgreSQL reads a bytea";
/// The error `encode(x, 'escape')` raises when a byte needs an octal escape, which no rule writes.
pub const UNREAD_ESCAPE_ERROR: &str = "no rule writes these bytes in escape format";
/// The error `unistr` of a column raises for a backslash, whose escapes no rule decodes.
pub const UNREAD_UNISTR_ERROR: &str = "no rule decodes the escapes of this text";
/// The error `to_ascii` raises without an encoding, the database's own being UTF8, a feature PostgreSQL's SQLSTATE 0A000 says it lacks.
pub const ASCII_ENCODING_ERROR: &str = "encoding conversion from UTF8 to ASCII not supported";
/// The encodings `to_ascii` converts from: the names PostgreSQL reads once it lowercases them and drops all but letters and digits, the code, and the character each byte from 128 up becomes.
pub const ASCII_TABLES: &[(&[&str], i64, &str)] = &[
    (
        &["latin1", "iso88591"],
        8,
        "                                  cL Y  \"Ca  -R     'u .,      ?AAAAAAACEEEEIIII NOOOOOxOUUUUYTBaaaaaaaceeeeiiii nooooo/ouuuuyty",
    ),
    (
        &["latin2", "iso88592"],
        9,
        "                                 A L LS \"SSTZ-ZZ a,l'ls ,sstz\"zzRAAAALCCCEEEEIIDDNNOOOOxRUUUUYTBraaaalccceeeeiiddnnoooo/ruuuuyt.",
    ),
    (
        &["latin9", "iso885915"],
        16,
        "                                  cL YS sCa  -R     Zu .z   EeY?AAAAAAACEEEEIIII NOOOOOxOUUUUYTBaaaaaaaceeeeiiii nooooo/ouuuuyty",
    ),
    (
        &["win1250", "windows1250"],
        29,
        "  ' \"    %S<STZZ `'\"\".--  s>stzz   L A  \"CS  -RZ  ,l'u .,as L\"lzRAAAALCCCEEEEIIDDNNOOOOxRUUUUYTBraaaalccceeeeiiddnnoooo/ruuuuyt ",
    ),
];
/// The digits of a zero decimal.
pub const ZERO_DIGITS: &str = "0";
/// The digits of one, the only dimension of the arrays the rules hold.
pub const ONE_DIGITS: &str = "1";
/// Minus zero as JSON writes it, which DuckDB's JSON writes as 0.
pub const MINUS_ZERO_DIGITS: &str = "-0";
/// The first character JSON writes as itself; those before it are controls written as escapes.
pub const JSON_FIRST_PRINTABLE: u32 = 0x20;
/// The tree's node kind of a keyword option, such as a JSON constructor's `ABSENT ON NULL`.
pub const OPTION_NODE: &str = "var";
/// The JSON constructor option that leaves out NULLs.
pub const ABSENT_ON_NULL: &str = "ABSENT ON NULL";
/// The JSON constructor option that keeps NULLs, as a written tree may hold it.
pub const NULL_ON_NULL: &str = "NULL ON NULL";
/// The JSON aggregate option that raises for a repeated key.
pub const UNIQUE_KEYS: &str = "WITH UNIQUE KEYS";
/// The JSON aggregate option that keeps repeated keys, as a written tree may hold it.
pub const NOT_UNIQUE_KEYS: &str = "WITHOUT UNIQUE KEYS";
/// The SQL/JSON calls that aggregate, which PostgreSQL rewrites into `json[b]_agg` and `json[b]_object_agg`.
pub const JSON_AGGREGATE_KINDS: &[&str] = &["JSON_ARRAYAGG", "JSON_OBJECTAGG"];
/// The JSON functions this rule converts.
pub const JSON_FUNCTIONS: &[&str] = &[
    "json_typeof",
    "jsonb_typeof",
    "json_array_length",
    "jsonb_array_length",
    "json_extract_path",
    "json_extract_path_text",
    "jsonb_extract_path",
    "jsonb_extract_path_text",
    "to_json",
    "to_jsonb",
    "array_to_json",
    "json_scalar",
    "json",
    "json_build_array",
    "jsonb_build_array",
    "json_build_object",
    "jsonb_build_object",
    "json_object",
    "jsonb_object",
    "json_serialize",
    "json_strip_nulls",
    "jsonb_strip_nulls",
    "jsonb_pretty",
    "jsonb_set",
    "jsonb_set_lax",
    "jsonb_insert",
];

/// Zero as a DOUBLE, which both signed zeros equal.
pub const DOUBLE_ZERO: f64 = 0.0;
/// Zero as a REAL, which both signed zeros equal.
pub const REAL_ZERO: f32 = 0.0;
/// The node kind of `%` and `MOD`, which PostgreSQL has for exact numbers only.
pub const MODULO_KIND: &str = "mod";
/// The symbol of a division, which raises for a zero divisor and checks only its dividend for overflow.
pub const DIVISION_SYMBOL: &str = "/";
/// The parser's literal type of a number.
pub const NUMBER_LITERAL: &str = "number";
/// The literal type the tree gives a quoted string.
pub const STRING_LITERAL: &str = "string";
/// The parser's name of the `character(n)` type.
pub const CHARACTER_TYPE: &str = "char";
/// The parser's name of an array type.
pub const ARRAY_TYPE: &str = "array";
/// The parser's node kind of `ILIKE`.
pub const ILIKE_KIND: &str = "i_like";
/// The operator testing a text's prefix.
pub const PREFIX_OPERATOR: &str = "^@";
/// The function `substring`, a regular expression extraction when its second argument is text.
pub const SUBSTRING_FUNCTION: &str = "substring";
/// The parser's name of the `bit varying` type.
pub const VARYING_BITS_TYPE: &str = "var_bit";
/// The fewest constants an `IN` list compares in its common type; with fewer, or any other item, each item takes its own `=`.
pub const MIN_LISTED_CONSTANTS: usize = 2;
/// The digits DuckDB keeps a product of two decimals of at most this many at; a wider product reads one side as one more.
pub const NARROW_PRODUCT_DIGITS: u8 = 18;

/// The functions named for a type, such as `int4('42')`, casting their argument to it; not `numeric(x)`, which PostgreSQL rejects as the type keyword.
pub(crate) const CAST_FUNCTIONS: &[(&str, CastTarget)] = &[
    ("int2", CastTarget::Exact(PostgresType::SmallInt)),
    ("int4", CastTarget::Exact(PostgresType::Integer)),
    ("int8", CastTarget::Exact(PostgresType::BigInt)),
    ("float4", CastTarget::Exact(PostgresType::Real)),
    ("float8", CastTarget::Exact(PostgresType::Double)),
    ("text", CastTarget::Exact(PostgresType::Text)),
    ("bool", CastTarget::Exact(PostgresType::Boolean)),
    ("date", CastTarget::Exact(PostgresType::Date)),
    ("uuid", CastTarget::Exact(PostgresType::Uuid)),
];

/// An overflow, which PostgreSQL raises with SQLSTATE 22003.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// A division by zero, SQLSTATE 22012.
const DIVISION: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// Text no number reads, SQLSTATE 22P02 for a number type.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// Text no boolean reads, SQLSTATE 22P02 for boolean.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};
/// Text no date reads.
const DATE_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::DateText,
    snowflake: &[],
};
/// Fields no time reads.
const TIME_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimeText,
    snowflake: &[],
};
/// Text no JSON reads, SQLSTATE 22P02 for json.
const JSON_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::JsonParse,
    snowflake: &[],
};
/// An argument the function rejects, such as text no UUID reads.
const ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// A row a UNIQUE, PRIMARY KEY or NOT NULL constraint refuses, SQLSTATE 23505 or 23502.
const CONSTRAINT_VIOLATION: FailureMode = FailureMode {
    kind: ErrorKind::ConstraintViolation,
    snowflake: &[],
};
/// A statement both engines reject before running it, such as a `MERGE` clause reading the side it cannot see, SQLSTATE 42P01.
const COMPILATION: FailureMode = FailureMode {
    kind: ErrorKind::Compilation,
    snowflake: &[],
};
/// How each rule's DuckDB SQL may fail as PostgreSQL does; PostgreSQL errors carry no Snowflake code.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (CONSTRAINT_RULE, &[CONSTRAINT_VIOLATION]),
    (ARITHMETIC_RULE, &[OVERFLOW]),
    (FLOAT_ARITHMETIC_RULE, &[OVERFLOW, DIVISION]),
    (DIVISION_RULE, &[DIVISION, OVERFLOW]),
    (SAME_FUNCTION_RULE, &[OVERFLOW]),
    (NUMBER_FUNCTION_RULE, &[OVERFLOW, ARGUMENT]),
    (SIZE_BYTES_RULE, &[ARGUMENT, NUMBER_TEXT, OVERFLOW]),
    (BIT_STRING_RULE, &[ARGUMENT, OVERFLOW]),
    (STRING_FUNCTION_RULE, &[ARGUMENT, OVERFLOW]),
    (BYTEA_RULE, &[ARGUMENT, OVERFLOW]),
    (ARRAY_RULE, &[ARGUMENT]),
    (SUBQUERY_RULE, &[ARGUMENT]),
    (JSON_RULE, &[ARGUMENT, JSON_TEXT]),
    (WINDOW_RULE, &[ARGUMENT]),
    (AGGREGATE_RULE, &[OVERFLOW]),
    (MERGE_RULE, &[ARGUMENT, COMPILATION]),
    (
        DATETIME_RULE,
        &[DATE_TEXT, TIME_TEXT, OVERFLOW, DIVISION, ARGUMENT],
    ),
    (
        CAST_RULE,
        &[
            OVERFLOW,
            NUMBER_TEXT,
            BOOLEAN_TEXT,
            DATE_TEXT,
            ARGUMENT,
            JSON_TEXT,
        ],
    ),
];

/// Creating, altering and dropping tables, views, schemas, sequences and indexes.
pub const DDL_RULE: &str = "rule.postgres.ddl";
/// Inserting, updating, deleting and truncating rows, and `SELECT INTO`.
pub const DML_RULE: &str = "rule.postgres.dml";
/// Writing rows to a table holding a UNIQUE, PRIMARY KEY or NOT NULL constraint, or adding a key to one, both engines refusing a row that breaks it.
pub const CONSTRAINT_RULE: &str = "rule.postgres.constraint";
/// `MERGE`, which raises as PostgreSQL does where its source matches one target row more than once under `UPDATE` or `DELETE`, and where a one-sided `WHEN` clause reads the other side.
pub const MERGE_RULE: &str = "rule.postgres.merge";
/// The polymorphic pseudo-types a SQL function's parameter or result may name, as PostgreSQL spells them.
pub(crate) const PSEUDO_TYPES: [(
    &str,
    crate::postgres::conversion::_helpers::support::scope::Pseudo,
); 7] = {
    use crate::postgres::conversion::_helpers::support::scope::Pseudo;
    [
        ("anyelement", Pseudo::Element),
        ("anyenum", Pseudo::Enum),
        ("anyarray", Pseudo::Array),
        ("anynonarray", Pseudo::NonArray),
        ("anycompatible", Pseudo::Compatible),
        ("anycompatiblearray", Pseudo::CompatibleArray),
        ("anycompatiblenonarray", Pseudo::CompatibleNonArray),
    ]
};
/// The attribute types a composite type may hold: each as DuckDB's plan names its struct field's type and as PostgreSQL's `format_type` writes it, so the types probe reads one back as the other. A declared `numeric(p, s)` reads back from DuckDB's `DECIMAL` width and scale.
pub(crate) const COMPOSITE_ATTRIBUTES: &[(PostgresType, &str, &str)] = &[
    (PostgresType::Boolean, "BOOLEAN", "boolean"),
    (PostgresType::SmallInt, "SMALLINT", "smallint"),
    (PostgresType::Integer, "INTEGER", "integer"),
    (PostgresType::BigInt, "BIGINT", "bigint"),
    (PostgresType::Real, "FLOAT", "real"),
    (PostgresType::Double, "DOUBLE", "double precision"),
    (PostgresType::Text, "VARCHAR", "text"),
    (PostgresType::Date, "DATE", "date"),
    (
        PostgresType::Timestamp,
        "TIMESTAMP",
        "timestamp without time zone",
    ),
    (
        PostgresType::Timestamptz,
        "TIMESTAMP WITH TIME ZONE",
        "timestamp with time zone",
    ),
    (PostgresType::Interval, "INTERVAL", "interval"),
    (PostgresType::Uuid, "UUID", "uuid"),
    (PostgresType::Bytea, "BLOB", "bytea"),
];
/// Writing a date, timestamp or integer by a literal `to_char` template, pattern by pattern, and reading text as a date, timestamp or number by a literal `to_date`, `to_timestamp` or `to_number` template.
pub const TEMPLATE_RULE: &str = "rule.postgres.template";
/// The functions that read a format template: `to_char` writes by one, the others read text by one.
pub(crate) const TEMPLATE_FUNCTIONS: &[&str] = &["to_char", "to_date", "to_number", "to_timestamp"];
/// PostgreSQL's number template patterns in the order of its keyword table, `NUM_keywords`, whose first match at a place is the pattern there; every one is matched so that one outside the subset is refused rather than read as text.
pub(crate) const NUMBER_PATTERNS: &[&str] = &[
    ",", ".", "0", "9", "B", "C", "D", "EEEE", "FM", "G", "L", "MI", "PL", "PR", "RN", "SG", "SP",
    "S", "TH", "V", "b", "c", "d", "eeee", "fm", "g", "l", "mi", "pl", "pr", "rn", "sg", "sp", "s",
    "th", "v",
];
/// The template functions that read text as a date or a timestamp.
pub(crate) const READER_FUNCTIONS: &[&str] = &["to_date", "to_timestamp"];
/// The template function that reads text as a number.
pub(crate) const TO_NUMBER_FUNCTION: &str = "to_number";
/// The one template function that writes a value by its template rather than reading text by one.
pub(crate) const TO_CHAR_FUNCTION: &str = "to_char";
/// PostgreSQL's datetime template patterns in the order of its keyword table, `DCH_keywords`, whose first match at a place is the pattern there; every one is matched so that one outside the subset is refused rather than read as text.
pub(crate) const DATETIME_PATTERNS: &[&str] = &[
    "A.D.", "A.M.", "AD", "AM", "B.C.", "BC", "CC", "DAY", "DDD", "DD", "DY", "Day", "Dy", "D",
    "FF1", "FF2", "FF3", "FF4", "FF5", "FF6", "FX", "HH24", "HH12", "HH", "IDDD", "ID", "IW",
    "IYYY", "IYY", "IY", "I", "J", "MI", "MM", "MONTH", "MON", "MS", "Month", "Mon", "OF", "P.M.",
    "PM", "Q", "RM", "SSSSS", "SSSS", "SS", "TZH", "TZM", "TZ", "US", "WW", "W", "Y,YYY", "YYYY",
    "YYY", "YY", "Y", "a.d.", "a.m.", "ad", "am", "b.c.", "bc", "cc", "day", "ddd", "dd", "dy",
    "d", "ff1", "ff2", "ff3", "ff4", "ff5", "ff6", "fx", "hh24", "hh12", "hh", "iddd", "id", "iw",
    "iyyy", "iyy", "iy", "i", "j", "mi", "mm", "month", "mon", "ms", "of", "p.m.", "pm", "q", "rm",
    "sssss", "ssss", "ss", "tzh", "tzm", "tz", "us", "ww", "w", "y,yyy", "yyyy", "yyy", "yy", "y",
];
/// The fill-mode prefix of a template pattern, which drops its padding.
pub(crate) const FILL_MODE_PREFIXES: &[&str] = &["FM", "fm"];
/// The ordinal suffixes of a numeric template pattern, and whether each writes capitals.
pub(crate) const ORDINAL_SUFFIXES: &[(&str, bool)] = &[("TH", true), ("th", false)];
/// The template prefixes no rule converts: `TM`, which writes names in the server's locale.
pub(crate) const UNSUPPORTED_AFFIXES: &[&str] = &["TM", "tm"];
/// The template patterns `to_date` and `to_timestamp` read, in capitals or in small letters, and the digits each reads when a digit follows it; their order is the order of the fields they set: year, month, day, hour, minute and second.
pub(crate) const READER_PATTERNS: &[(&str, usize)] = &[
    ("YYYY", 4),
    ("MM", 2),
    ("DD", 2),
    ("HH24", 2),
    ("MI", 2),
    ("SS", 2),
];
/// The regular expression class of a blank as PostgreSQL's `isspace` reads one in the C locale.
pub(crate) const BLANK_CLASS: &str = "[[:space:]]";
/// The regular expression class of a blank or a separator, which a template's separator or blank matches outside FX mode.
pub(crate) const SEPARATOR_CLASS: &str = "[[:space:][:punct:]]";
/// The error text read by a template raises where PostgreSQL rejects a field: text that is no number where one is read, too short for a field read to its width, a field read twice with two values, or a value out of its field's range.
pub const TEMPLATE_FIELD_ERROR: &str =
    "invalid date field format: PostgreSQL rejects this text's fields by the template";
/// The last year of PostgreSQL's dates and of its timestamps.
pub const LAST_DATE_YEAR: i64 = 5_874_897;
pub const LAST_TIMESTAMP_YEAR: i64 = 294_276;
/// PostgreSQL's first year, 4714 BC, as DuckDB counts years, and its first month and day in it.
pub const FIRST_YEAR: (i64, i64, i64) = (-4_713, 11, 24);
/// The `printf` conversion of a month or day name PostgreSQL pads to nine characters.
pub(crate) const NAME_WIDTH: &str = "%-9s";
/// The parser's kind of a `FROM` function call with a column definition list.
pub const COLUMN_DEFINITIONS: &str = "COLUMN DEFINITIONS";
/// The lambda parameter holding a polymorphic function call's arguments, each by its position.
pub const ROUTINE_ARGUMENTS: &str = "routine_arguments";
/// The function naming the action a `MERGE` row took, which DuckDB reads as a column of its `RETURNING`.
pub const MERGE_ACTION_FUNCTION: &str = "merge_action";
/// A serial column: an integer drawing its default from its own sequence, `<table>_<column>_seq`.
pub const SERIAL_RULE: &str = "rule.postgres.serial";
/// `nextval` and `currval` of a sequence the statement names by a literal.
pub const SEQUENCE_RULE: &str = "rule.postgres.sequence";
/// `PREPARE`, `EXECUTE` and `DEALLOCATE`.
pub const PREPARED_RULE: &str = "rule.postgres.prepared";
/// Transactions and the time zone setting.
pub const SESSION_RULE: &str = "rule.postgres.session";
/// The keyword a stored value is `DEFAULT` with.
pub const DEFAULT_KEYWORD: &str = "DEFAULT";
/// PostgreSQL's default schema, DuckDB's `main`.
pub const PUBLIC_SCHEMA: &str = "public";
/// The setting naming the schemas unqualified names resolve in, which `SET SCHEMA` also sets.
pub const SEARCH_PATH_SETTING: &str = "search_path";
/// The serial types and the integer each stores.
pub const SERIAL_TYPES: &[(&str, crate::postgres::conversion::models::PostgresType)] = &[
    (
        "smallserial",
        crate::postgres::conversion::models::PostgresType::SmallInt,
    ),
    (
        "serial",
        crate::postgres::conversion::models::PostgresType::Integer,
    ),
    (
        "bigserial",
        crate::postgres::conversion::models::PostgresType::BigInt,
    ),
];
/// The rule that converts a SQL function the script creates to a DuckDB macro, and a call of it to a call of the macro.
pub const ROUTINE_RULE: &str = "rule.postgres.routine";
/// The object kinds that name a SQL function: `FUNCTION`, and `ROUTINE`, which names a function or a procedure.
pub const ROUTINE_KINDS: &[&str] = &["FUNCTION", "ROUTINE"];
/// The only language whose functions convert: SQL, whose body converts as any expression does.
pub const SQL_LANGUAGE: &str = "sql";
/// The options a converted function may set: its language and body, each at most once, and one each of the NULL-input behaviour and the volatility.
pub const ROUTINE_OPTIONS: &[&str] = &["LANGUAGE", "AS"];
/// The options that set the NULL-input behaviour: `STRICT`, as `RETURNS NULL ON NULL INPUT` is also kept, and `CALLED ON NULL INPUT`.
pub const NULL_INPUT_OPTIONS: &[&str] = &["STRICT", "CALLED ON NULL INPUT"];
/// The option that makes a NULL argument return NULL without evaluating the body.
pub const STRICT_OPTION: &str = "STRICT";
/// The volatility options; each only promises what a body reading nothing but its arguments already keeps.
pub const VOLATILITY_OPTIONS: &[&str] = &["IMMUTABLE", "STABLE", "VOLATILE"];
/// The parser's node of a `RETURN` statement in a `BEGIN ATOMIC` body.
pub const RETURN_NODE: &str = "return_stmt";
/// The argument modes a routine's signature may name: only `IN`, PostgreSQL's default.
pub const IN_MODE: &str = "IN";
/// The `pg_catalog` functions with a stable or volatile form, one name per line, as PostgreSQL 18.6's `pg_proc` marks them.
pub const NON_IMMUTABLE_FUNCTIONS: &str = include_str!("non_immutable_functions.txt");
/// The column types DuckDB stores, orders and returns as PostgreSQL does, beside declared numerics.
pub const STORED_TYPES: &[crate::postgres::conversion::models::PostgresType] = &[
    crate::postgres::conversion::models::PostgresType::Boolean,
    crate::postgres::conversion::models::PostgresType::SmallInt,
    crate::postgres::conversion::models::PostgresType::Integer,
    crate::postgres::conversion::models::PostgresType::BigInt,
    crate::postgres::conversion::models::PostgresType::Real,
    crate::postgres::conversion::models::PostgresType::Double,
    crate::postgres::conversion::models::PostgresType::Text,
    crate::postgres::conversion::models::PostgresType::Date,
];
/// The column type changes every value survives unchanged: an integer to a wider one.
pub const WIDENED_TYPES: &[(
    crate::postgres::conversion::models::PostgresType,
    crate::postgres::conversion::models::PostgresType,
)] = &[
    (
        crate::postgres::conversion::models::PostgresType::SmallInt,
        crate::postgres::conversion::models::PostgresType::Integer,
    ),
    (
        crate::postgres::conversion::models::PostgresType::SmallInt,
        crate::postgres::conversion::models::PostgresType::BigInt,
    ),
    (
        crate::postgres::conversion::models::PostgresType::Integer,
        crate::postgres::conversion::models::PostgresType::BigInt,
    ),
];
/// The objects a `DROP` converts.
pub const DROPPED_KINDS: &[&str] = &["TABLE", "VIEW", "SEQUENCE", "SCHEMA", "INDEX", "TYPE"];
/// The kind a `CREATE TYPE` or `DROP TYPE` names.
pub const TYPE_KIND: &str = "TYPE";
/// The kind a `DROP SCHEMA` names.
pub const SCHEMA_KIND: &str = "SCHEMA";
/// The boolean constants as the converter writes them, lower-cased.
pub const BOOLEAN_CONSTANTS: &[&str] = &["true", "false"];
/// The function returning the session's last nextval, read as `currval` of the sequence the script shows.
pub const LASTVAL_FUNCTION: &str = "lastval";
/// The kind a `DROP INDEX` names.
pub const INDEX_KIND: &str = "INDEX";
/// The one setting an effect case sets on DuckDB, as the parser folds it.
pub const TIME_ZONE_SETTING: &str = "timezone";
/// The name the parser gives a call of the GROUPING keyword, in capitals, apart from a user function named grouping.
pub const GROUPING_FUNCTION: &str = "GROUPING";
/// The enum functions, which convert only cast to text or text[] over an enum type an effect script created.
pub const ENUM_FUNCTIONS: [&str; 3] = ["enum_first", "enum_last", "enum_range"];
/// The DuckDB type an enum value is held in: its label's position, which orders it as PostgreSQL orders enum values, and the label.
pub const ENUM_VALUE: &str = "STRUCT(position INTEGER, label VARCHAR)";
/// The field the catalog pass writes on a cast to an enum type the script created: the type's place among them.
pub const ENUM_ID: &str = "enum_id";
/// The field the catalog pass writes on a cast to an enum type the script created: its labels in order.
pub const ENUM_LABELS: &str = "enum_labels";
/// What PostgreSQL raises for text that is no label of the enum type (SQLSTATE 22P02).
pub const ENUM_INPUT_ERROR: &str = "invalid input value for enum";
/// The parser's name of the `text` type.
pub const TEXT_TYPE: &str = "text";
/// The parser's name of a type a script created.
pub const CUSTOM_TYPE: &str = "custom";
/// The element text `array_out` quotes so it is not read as a NULL element.
pub const NULL_ELEMENT: &str = "null";
/// The characters `array_out` quotes an element for: braces, a quote, the delimiter, a backslash and white space.
pub const ARRAY_SPECIAL_CHARACTERS: [char; 11] = [
    '{', '}', '"', ',', '\\', ' ', '\t', '\n', '\r', '\x0B', '\x0C',
];
/// The functions that read the session's search path, which the PostgreSQL profile leaves at `"$user", public`.
pub const SCHEMA_PATH_FUNCTIONS: [&str; 2] = ["current_schema", "current_schemas"];
/// The schema `current_schema` names under the profile's search path, the first that exists: no schema is named after the session user.
pub const CURRENT_SCHEMA: &str = "public";
/// The column `SHOW TimeZone` returns, named as PostgreSQL names the setting, which DuckDB's `current_setting` reads under the same name.
pub const TIME_ZONE_COLUMN: &str = "TimeZone";
/// A probe of catalogue facts, named when its kind has no DuckDB reading.
pub const CATALOGUE_PROBE: &str = "catalogue";
/// The probe of the case's schemas, tables and views.
pub const TABLES_PROBE: &str = "tables";
/// The probe of named sequences.
pub const SEQUENCES_PROBE: &str = "sequences";
/// The probe of named indexes.
pub const INDEXES_PROBE: &str = "indexes";
/// The probe of named settings.
pub const SESSION_PROBE: &str = "session";
/// The probe of a table's or view's comments.
pub const COMMENTS_PROBE: &str = "comments";
/// The catalogue probe of named types: each enum's labels in order, as PostgreSQL's probe also lists a composite's attributes.
pub const TYPES_PROBE: &str = "types";
/// The schema an unqualified name reaches: PostgreSQL's `public`, DuckDB's `main`.
pub const DEFAULT_SCHEMAS: (&str, &str) = ("public", "main");
/// The index method DuckDB's indexes share with PostgreSQL's default.
pub const BTREE_METHOD: &str = "btree";
/// The case's schemas, tables and views on DuckDB, PostgreSQL's `public` for DuckDB's `main`.
pub const TABLES_QUERY: &str = "SELECT 'schema' AS kind, CASE schema_name WHEN 'main' THEN 'public' ELSE schema_name END AS schema_name, '' AS name \
     FROM information_schema.schemata WHERE catalog_name = current_database() AND schema_name NOT IN ('information_schema', 'pg_catalog') \
     UNION ALL SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END, CASE table_schema WHEN 'main' THEN 'public' ELSE table_schema END, table_name \
     FROM information_schema.tables WHERE table_catalog = current_database() ORDER BY ALL";
/// The time zone on DuckDB, its default `Etc/UTC` written `UTC`, as PostgreSQL reports it.
pub const SESSION_QUERY: &str = "SELECT 'timezone' AS name, CASE current_setting('TimeZone') WHEN 'Etc/UTC' THEN 'UTC' \
     ELSE current_setting('TimeZone') END AS value";
/// The column constraint naming a table's primary key, which a table declares at most once.
pub const PRIMARY_KEY: &str = "PRIMARY KEY";
/// The column constraint and table constraint making its columns unique.
pub const UNIQUE_KEY: &str = "UNIQUE";
/// The clause of a table constraint taking over an existing unique index.
pub const USING_INDEX: &str = "USING INDEX";
/// The column constraint refusing NULL.
pub const NOT_NULL: &str = "NOT NULL";
/// The construct a function call's argument is recorded under in its shape; it opens no rule, so it records no shape of its own.
pub const ARGUMENT_CONSTRUCT: &str = "argument";
/// The `+` and `-` of date and time operands PostgreSQL 18 resolves, as `(kind, left, right)` by the recording's type names, implicit casts included; any other pair of them it rejects.
pub const DATETIME_OPERATORS: &[(&str, &str, &str)] = &[
    ("sub", "DATE", "DATE"),
    ("sub", "DATE", "TIMESTAMP"),
    ("sub", "DATE", "TIMESTAMPTZ"),
    ("add", "DATE", "TIME"),
    ("sub", "DATE", "TIME"),
    ("add", "DATE", "INTERVAL"),
    ("sub", "DATE", "INTERVAL"),
    ("add", "DATE", "INT4"),
    ("sub", "DATE", "INT4"),
    ("add", "DATE", "INT2"),
    ("sub", "DATE", "INT2"),
    ("sub", "TIMESTAMP", "DATE"),
    ("sub", "TIMESTAMP", "TIMESTAMP"),
    ("sub", "TIMESTAMP", "TIMESTAMPTZ"),
    ("add", "TIMESTAMP", "TIME"),
    ("sub", "TIMESTAMP", "TIME"),
    ("add", "TIMESTAMP", "INTERVAL"),
    ("sub", "TIMESTAMP", "INTERVAL"),
    ("sub", "TIMESTAMPTZ", "DATE"),
    ("sub", "TIMESTAMPTZ", "TIMESTAMP"),
    ("sub", "TIMESTAMPTZ", "TIMESTAMPTZ"),
    ("add", "TIMESTAMPTZ", "TIME"),
    ("sub", "TIMESTAMPTZ", "TIME"),
    ("add", "TIMESTAMPTZ", "INTERVAL"),
    ("sub", "TIMESTAMPTZ", "INTERVAL"),
    ("add", "TIME", "DATE"),
    ("add", "TIME", "TIMESTAMP"),
    ("add", "TIME", "TIMESTAMPTZ"),
    ("sub", "TIME", "TIME"),
    ("add", "TIME", "INTERVAL"),
    ("sub", "TIME", "INTERVAL"),
    ("add", "INTERVAL", "DATE"),
    ("add", "INTERVAL", "TIMESTAMP"),
    ("add", "INTERVAL", "TIMESTAMPTZ"),
    ("add", "INTERVAL", "TIME"),
    ("sub", "INTERVAL", "TIME"),
    ("add", "INTERVAL", "INTERVAL"),
    ("sub", "INTERVAL", "INTERVAL"),
    ("add", "INT4", "DATE"),
    ("add", "INT2", "DATE"),
];
/// The `kind` of a `CREATE`, `DROP` or `COMMENT ON` naming a view.
pub const VIEW_KIND: &str = "VIEW";
/// The parser's node of a function call, whose argument types a `DROP` or `ALTER` signature lists.
pub const FUNCTION_NODE: &str = "function";
/// The head of a `MERGE` clause that inserts the source rows no target row matches.
pub const MERGE_INSERT_HEAD: &str = "WHEN NOT MATCHED";
/// The `RESET` that returns every setting to its default.
pub const RESET_ALL: &str = "RESET ALL";
/// The verb that returns one setting to its default.
pub const RESET_VERB: &str = "RESET";
/// The spelling a refused `SET` or `RESET` of one setting names: the tree reads `SET NAMES` as `SET client_encoding`, `SET SCHEMA` as `SET search_path` and `SET TIME ZONE` as `SET timezone`, so coverage pairs it with the statement's own key, which the reader takes from its words, to name the one form.
pub const SET_STATEMENT_SYNTAX: &str = "set_statement";
/// The spelling a refused relation named database.schema.table names, so the refusal reaches that one form rather than every form its query uses.
pub const DATABASE_QUALIFIED_NAME_SYNTAX: &str = "database_qualified_name";
/// DuckDB's words for a join without a condition.
pub const CROSS_JOIN_WORDS: &str = "CROSS JOIN";
/// The set-returning function a rule converts beyond the select list where its arguments allow.
pub const GENERATE_SERIES: &str = "generate_series";
/// The `make_` constructor that reads a time zone as its seventh argument.
pub const MAKE_TIMESTAMPTZ: &str = "make_timestamptz";
/// The check `make_interval` folds to when its literal fields already lie outside their range.
pub const NEVER_IN_RANGE: &str = "FALSE";
/// The most fractional-second digits a PostgreSQL timestamp or clock value keeps.
pub const MAX_TIMESTAMP_PRECISION: u32 = 6;
/// The types PostgreSQL's OVERLAPS takes, every end of one of them.
pub const OVERLAPS_TYPES: [PostgresType; 4] = [
    PostgresType::Date,
    PostgresType::Timestamp,
    PostgresType::Timestamptz,
    PostgresType::Time,
];
/// The start types an OVERLAPS period given by its length takes, as PostgreSQL's SQL overloads add the length to them.
pub const LENGTH_START_TYPES: [PostgresType; 3] = [
    PostgresType::Timestamp,
    PostgresType::Timestamptz,
    PostgresType::Time,
];
/// PostgreSQL's message for a `width_bucket` count below 1.
pub const BUCKET_COUNT_ERROR: &str = "count must be greater than zero";
/// PostgreSQL's message for a NaN `width_bucket` operand or bound.
pub const BUCKET_NAN_ERROR: &str = "operand, lower bound, and upper bound cannot be NaN";
/// PostgreSQL's message for an infinite `width_bucket` bound.
pub const BUCKET_FINITE_ERROR: &str = "lower and upper bounds must be finite";
/// PostgreSQL's message for equal `width_bucket` bounds.
pub const BUCKET_EQUAL_ERROR: &str = "lower bound cannot equal upper bound";
/// The bytes `pg_size_pretty` writes as bytes while they stay strictly within, either way.
pub const BYTES_LIMIT: i64 = 10 * 1024;
/// The size `pg_size_pretty` writes in a half-rounded unit while it stays strictly within, either way.
pub const ROUNDED_LIMIT: i64 = 20 * 1024 - 1;
/// `pg_size_pretty`'s half-rounded units, each with the bit shift that divides bytes into twice its size.
pub const SIZE_UNITS: [(&str, u32); 5] =
    [("kB", 9), ("MB", 19), ("GB", 29), ("TB", 39), ("PB", 49)];
/// The units `pg_size_bytes` reads, case-insensitively, each with the bit shift that multiplies its number into bytes.
pub const SIZE_BYTES_UNITS: [(&str, u32); 7] = [
    ("bytes", 0),
    ("B", 0),
    ("kB", 10),
    ("MB", 20),
    ("GB", 30),
    ("TB", 40),
    ("PB", 50),
];
/// PostgreSQL's message for a `pg_size_bytes` text with no number or no known unit (SQLSTATE 22023).
pub const INVALID_SIZE_ERROR: &str = "invalid size";
/// PostgreSQL's message for text, such as a `pg_size_bytes` number, its `numeric` input does not read (SQLSTATE 22P02).
pub const NUMERIC_TEXT_ERROR: &str = "invalid input syntax for type numeric";
/// The error a `bigint` result too large raises, as PostgreSQL's message reads; DuckDB's kinds read it as an overflow.
pub const BIGINT_OVERFLOW_ERROR: &str = "bigint out of range";
/// The largest exponent PostgreSQL's `numeric` input reads; a larger one overflows (SQLSTATE 22003).
pub const MAX_NUMERIC_EXPONENT: i64 = 1_073_741_823;
/// The most decimal places either way a `pg_size_bytes` literal folds at; PostgreSQL's `numeric` input holds more, so a literal beyond is refused rather than guessed.
pub const MAX_FOLDED_SIZE_SCALE: i64 = 1000;
/// The fields an interval qualifier names, from the largest.
pub const INTERVAL_FIELDS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];
/// The interval qualifiers PostgreSQL takes, as their first and last fields: one field, or a range.
pub const INTERVAL_FIELD_RANGES: [(&str, &str); 13] = [
    ("year", "year"),
    ("month", "month"),
    ("day", "day"),
    ("hour", "hour"),
    ("minute", "minute"),
    ("second", "second"),
    ("year", "month"),
    ("day", "hour"),
    ("day", "minute"),
    ("day", "second"),
    ("hour", "minute"),
    ("hour", "second"),
    ("minute", "second"),
];
/// How the parser names an interval of a precision and no fields, as `interval(2)`, before the digits.
pub const INTERVAL_PRECISION_START: &str = "interval(";
/// The fields an OVERLAPS binds its four ends to once, when one is too long to repeat: each period's start and end.
pub const PERIOD_FIELDS: [&str; 4] = ["s1", "e1", "s2", "e2"];
/// A bare NULL as converted SQL writes it, untyped.
pub const NULL_SQL: &str = "NULL";
/// The lambda parameter holding those fields.
pub const PERIOD_ENDS: &str = "period_ends";
/// How a typed date or time literal starts in DuckDB SQL, followed by its quoted text.
pub const TYPED_DATETIME_STARTS: [&str; 4] = ["DATE '", "TIMESTAMP '", "TIMESTAMPTZ '", "TIME '"];
/// What PostgreSQL's `json_to_record` and `jsonb_to_record` raise, before the function's name, for a value that is not NULL when no column definition list gives the row type (SQLSTATE 0A000).
pub const ROW_TYPE_ERROR: &str = "could not determine row type for result of";
/// The most digits a bigint's whole part holds: 10^19 is past it whatever the unit multiplies.
pub const BIGINT_WHOLE_DIGITS: i64 = 19;
/// The one of coalesce, greatest and least that picks no value by ordering.
pub const COALESCE: &str = "coalesce";
/// Each SQL clock keyword and the DuckDB call reading the same value, the transaction's start: written as a call because DuckDB binds a bare keyword to a column or select-list alias of that name first.
pub const CLOCK_CALLS: [(&str, &str); 5] = [
    ("current_date", "current_date()"),
    ("current_timestamp", "get_current_timestamp()"),
    ("localtimestamp", "current_localtimestamp()"),
    ("localtime", "current_localtime()"),
    ("current_time", "get_current_time()"),
];
/// The fewest digits of the year a timestamp text gives before its first `-`.
pub const YEAR_DIGITS: usize = 4;
/// The least 64-bit integer, -2^63, which a double holds exactly; PostgreSQL's `FLOAT8_FITS_IN_INT64` takes a double from it up to its negation.
pub const I64_MIN_FLOAT: f64 = i64::MIN as f64;
/// Each overload of a built-in function that declares its parameter names, as PostgreSQL 18's `pg_proc` lists them for the functions a rule converts: its name, its parameters without a default, then its parameters with one.
pub const NAMED_PARAMETERS: &[(&str, &[&str], &[&str])] = &[
    ("array_sort", &["array", "descending"], &[]),
    ("array_sort", &["array", "descending", "nulls_first"], &[]),
    ("json_strip_nulls", &["target"], &["strip_in_arrays"]),
    ("jsonb_strip_nulls", &["target"], &["strip_in_arrays"]),
    ("make_date", &["year", "month", "day"], &[]),
    (
        "make_interval",
        &[],
        &["years", "months", "weeks", "days", "hours", "mins", "secs"],
    ),
    ("make_time", &["hour", "min", "sec"], &[]),
    (
        "make_timestamp",
        &["year", "month", "mday", "hour", "min", "sec"],
        &[],
    ),
    (
        "make_timestamptz",
        &["year", "month", "mday", "hour", "min", "sec"],
        &[],
    ),
    (
        "make_timestamptz",
        &["year", "month", "mday", "hour", "min", "sec", "timezone"],
        &[],
    ),
    ("parse_ident", &["str"], &["strict"]),
    ("regexp_count", &["string", "pattern"], &[]),
    ("regexp_count", &["string", "pattern", "start"], &[]),
    (
        "regexp_count",
        &["string", "pattern", "start", "flags"],
        &[],
    ),
    ("regexp_instr", &["string", "pattern"], &[]),
    ("regexp_instr", &["string", "pattern", "start"], &[]),
    ("regexp_instr", &["string", "pattern", "start", "N"], &[]),
    (
        "regexp_instr",
        &["string", "pattern", "start", "N", "endoption"],
        &[],
    ),
    (
        "regexp_instr",
        &["string", "pattern", "start", "N", "endoption", "flags"],
        &[],
    ),
    (
        "regexp_instr",
        &[
            "string",
            "pattern",
            "start",
            "N",
            "endoption",
            "flags",
            "subexpr",
        ],
        &[],
    ),
    ("regexp_like", &["string", "pattern"], &[]),
    ("regexp_like", &["string", "pattern", "flags"], &[]),
    ("regexp_match", &["string", "pattern"], &[]),
    ("regexp_match", &["string", "pattern", "flags"], &[]),
    ("regexp_matches", &["string", "pattern"], &[]),
    ("regexp_matches", &["string", "pattern", "flags"], &[]),
    ("regexp_replace", &["string", "pattern", "replacement"], &[]),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "flags"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start", "N"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start", "N", "flags"],
        &[],
    ),
    ("regexp_split_to_array", &["string", "pattern"], &[]),
    (
        "regexp_split_to_array",
        &["string", "pattern", "flags"],
        &[],
    ),
    ("regexp_split_to_table", &["string", "pattern"], &[]),
    (
        "regexp_split_to_table",
        &["string", "pattern", "flags"],
        &[],
    ),
    ("regexp_substr", &["string", "pattern"], &[]),
    ("regexp_substr", &["string", "pattern", "start"], &[]),
    ("regexp_substr", &["string", "pattern", "start", "N"], &[]),
    (
        "regexp_substr",
        &["string", "pattern", "start", "N", "flags"],
        &[],
    ),
    (
        "regexp_substr",
        &["string", "pattern", "start", "N", "flags", "subexpr"],
        &[],
    ),
];
/// The DuckDB variable a statement with nothing to run sets, so the statement still runs as one: the value names what it stands for.
pub const SKIPPED_VARIABLE: &str = "sqlbabel_skipped";
/// The setting `SET NAMES` changes.
pub const CLIENT_ENCODING_SETTING: &str = "client_encoding";
/// PostgreSQL's names of UTF-8, as it reads an encoding name: lower case, every character but letters and digits dropped.
pub const UTF8_ENCODING_NAMES: &[&str] = &["utf8", "unicode"];
/// The statement that rolls back to a savepoint, which DuckDB cannot run.
pub const ROLLBACK_TO: &str = "ROLLBACK TO";
/// The expression kinds DuckDB evaluates every operand of: a parameter read through only these is read whenever a macro's body is.
pub const EAGER_KINDS: &[&str] = &[
    "paren",
    "cast",
    "neg",
    "pos",
    "add",
    "sub",
    "mul",
    "concat",
    "eq",
    "neq",
    "lt",
    "lte",
    "gt",
    "gte",
    "null_safe_eq",
    "null_safe_neq",
    "not",
    "is_null",
    "is_true",
    "is_false",
];
/// The node of a NULL constant.
pub const NULL_NODE: &str = "null";
/// The utility statements that open an explicit transaction.
pub const TRANSACTION_STARTS: &[&str] = &["BEGIN", "START TRANSACTION"];
/// The statements whose expressions PostgreSQL evaluates when the statement itself runs; any other keeps them for a later statement, as a prepared statement, a view or a column default does.
pub const RUN_NOW_STATEMENTS: &[&str] = &[
    "insert",
    "update",
    "delete",
    "merge",
    "select",
    "truncate",
    "utility_statement",
];
