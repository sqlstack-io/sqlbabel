//! How BigQuery results name their types and write their cells, and how BigQuery names its errors.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// The result types whose cells decode to a DuckDB-comparable value.
pub const INT64_TYPE: &str = "INT64";
pub const FLOAT64_TYPE: &str = "FLOAT64";
pub const NUMERIC_TYPE: &str = "NUMERIC";
pub const BIGNUMERIC_TYPE: &str = "BIGNUMERIC";
pub const BOOL_TYPE: &str = "BOOL";
pub const BYTES_TYPE: &str = "BYTES";
pub const STRING_TYPE: &str = "STRING";
pub const GEOGRAPHY_TYPE: &str = "GEOGRAPHY";
pub const JSON_TYPE: &str = "JSON";
pub const DATE_TYPE: &str = "DATE";
pub const DATETIME_TYPE: &str = "DATETIME";
pub const TIME_TYPE: &str = "TIME";
pub const TIMESTAMP_TYPE: &str = "TIMESTAMP";
pub const INTERVAL_TYPE: &str = "INTERVAL";
/// The digits after the point an `INTERVAL` cell may write, nanoseconds; those past the sixth must be zero.
pub const INTERVAL_FRACTION_DIGITS: usize = 9;
/// The digits after the point of a microsecond.
pub const MICROSECOND_DIGITS: usize = 6;
pub const MONTHS_PER_YEAR: i64 = 12;
pub const MINUTES_PER_HOUR: i64 = 60;
pub const SECONDS_PER_MINUTE: i64 = 60;
pub const MICROS_PER_SECOND: i64 = 1_000_000;
pub const NANOS_PER_MICRO: i64 = 1_000;
/// The zone a `TIMESTAMP` cell is read in: the recorder asks for microseconds since the Unix epoch in UTC.
pub const UTC_ZONE: &str = "UTC";
/// How the recorded type of an array column starts: `ARRAY<element>`.
pub const ARRAY_START: &str = "ARRAY<";
/// How the recorded type of a struct column starts: `STRUCT<name type, ...>`.
pub const STRUCT_START: &str = "STRUCT<";
/// How the recorded type of a range column starts: `RANGE<element>`, of DATE, DATETIME or TIMESTAMP.
pub const RANGE_START: &str = "RANGE<";
/// How the jobs API writes a range: `[start, end)`, a missing bound as `UNBOUNDED`.
pub const RANGE_OPEN: &str = "[";
pub const RANGE_CLOSE: &str = ")";
pub const RANGE_SEPARATOR: &str = ", ";
pub const UNBOUNDED_TEXT: &str = "UNBOUNDED";
/// The fields a range decodes to, as the conversion writes a range: its start and its end, NULL when unbounded.
pub const RANGE_FIELDS: [&str; 2] = ["lo", "hi"];
/// The name of an array's element field in Arrow, as DuckDB names it.
pub const LIST_ITEM: &str = "l";
/// NUMERIC's 38 digits, 9 after the point.
pub const NUMERIC_PRECISION: u8 = 38;
pub const NUMERIC_SCALE: i8 = 9;
/// How the jobs API writes a BOOL.
pub const TRUE_TEXT: &str = "true";
pub const FALSE_TEXT: &str = "false";
/// The FLOAT64 values the jobs API writes as words.
pub const SPECIAL_FLOATS: [(&str, f64); 3] = [
    ("NaN", f64::NAN),
    ("Infinity", f64::INFINITY),
    ("-Infinity", f64::NEG_INFINITY),
];
/// The start of BigQuery's error for a value a parameterized column's limit rejects: `Field <name>: ` before the column's type.
pub const COLUMN_LIMIT_START: &str = "Field ";
/// The parameterized types whose limits BigQuery checks when writing a column, each as its error names it before its parameters.
pub const LIMITED_TYPES: &[&str] = &["STRING(", "BYTES(", "NUMERIC(", "BIGNUMERIC("];
/// What follows a limited type's parameters in its error: a STRING or BYTES length, or a NUMERIC or BIGNUMERIC precision and scale.
pub const LIMIT_FRAGMENTS: &[&str] = &[") has maximum length ", ") has precision "];
/// The kinds of BigQuery runtime errors by how their message starts.
pub const MESSAGE_KINDS: &[(&str, ErrorKind)] = &[
    ("division by zero", ErrorKind::DivisionByZero),
    ("Integer Overflow", ErrorKind::NumericOverflow),
    ("int64 overflow", ErrorKind::NumericOverflow),
    ("double overflow", ErrorKind::NumericOverflow),
    ("numeric overflow", ErrorKind::NumericOverflow),
    (
        "Error in SUM aggregation: integer overflow",
        ErrorKind::NumericOverflow,
    ),
    (
        "Error in SUM aggregation: numeric overflow",
        ErrorKind::NumericOverflow,
    ),
    (
        "Error in AVERAGE aggregation: floating point overflow",
        ErrorKind::NumericOverflow,
    ),
    ("Array index ", ErrorKind::InvalidArgument),
    (
        "Array cannot have a null element",
        ErrorKind::InvalidArgument,
    ),
    (
        "Scalar subquery produced more than one element",
        ErrorKind::InvalidArgument,
    ),
    (
        "GENERATE_ARRAY step cannot be 0",
        ErrorKind::InvalidArgument,
    ),
    (
        "GENERATE_ARRAY start, end, and step cannot be NaN",
        ErrorKind::InvalidArgument,
    ),
    (
        "GENERATE_ARRAY step cannot be +/-inf",
        ErrorKind::InvalidArgument,
    ),
    (
        "Range start element must be smaller than range end element",
        ErrorKind::InvalidArgument,
    ),
    (
        "Provided RANGE inputs do not overlap",
        ErrorKind::InvalidArgument,
    ),
    (
        "input RANGE cannot have UNBOUNDED endpoints",
        ErrorKind::InvalidArgument,
    ),
    (
        "ARRAY_FIRST cannot get the first element of an empty array",
        ErrorKind::InvalidArgument,
    ),
    (
        "ARRAY_LAST cannot get the last element of an empty array",
        ErrorKind::InvalidArgument,
    ),
    ("Out of Range Error", ErrorKind::NumericOverflow),
    ("Error: Out of Range Error", ErrorKind::NumericOverflow),
    (
        "Error: Invalid Input Error: Object {",
        ErrorKind::InvalidArgument,
    ),
    (
        "Conversion Error: Could not decode string as base64",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: Invalid input for binary digit",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: 'to_base' ",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: JSON key cannot be NULL",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: json_group_object key cannot be NULL",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: Mismatch Function: Strings must be of equal length!",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: Jaccard Function: An argument too short!",
        ErrorKind::InvalidArgument,
    ),
    ("Conversion Error: Malformed JSON", ErrorKind::JsonParse),
    (
        "Floating point error in function",
        ErrorKind::InvalidArgument,
    ),
    (
        "Argument to SQRT cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    (
        "Bitwise shift by negative offset",
        ErrorKind::InvalidArgument,
    ),
    (
        "Bitwise binary operator for BYTES requires equal length",
        ErrorKind::InvalidArgument,
    ),
    (
        "Second argument in LEFT() cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    (
        "Second argument in RIGHT() cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    (
        "Second argument (repeat count) for REPEAT cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    (
        "Second argument (output size) for LPAD/RPAD cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    (
        "Third argument (pad pattern) for LPAD/RPAD cannot be empty",
        ErrorKind::InvalidArgument,
    ),
    ("Position must be non-zero", ErrorKind::InvalidArgument),
    (
        "Invalid Input Error: a vector function argument can not contain NULL values",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid Input Error: list dimensions must be equal",
        ErrorKind::InvalidArgument,
    ),
    (
        "Conversion Error: Cannot cast list with length",
        ErrorKind::InvalidArgument,
    ),
    (
        "Not implemented Error: Period must be greater than 0",
        ErrorKind::InvalidArgument,
    ),
    (
        "Not implemented Error: Day intervals cannot have time component",
        ErrorKind::InvalidArgument,
    ),
    (
        "Not implemented Error: Month intervals cannot have day or time component",
        ErrorKind::InvalidArgument,
    ),
    ("Duplicate character", ErrorKind::InvalidArgument),
    (
        "max_distance must be non-negative",
        ErrorKind::InvalidArgument,
    ),
    ("Occurrence must be positive", ErrorKind::InvalidArgument),
    (
        "Cannot parse regular expression",
        ErrorKind::InvalidArgument,
    ),
    (
        "Output of LPAD/RPAD exceeds max allowed output size",
        ErrorKind::InvalidArgument,
    ),
    (
        "Output of REPEAT exceeds max allowed output size",
        ErrorKind::InvalidArgument,
    ),
    (
        "Third argument in SUBSTR() cannot be negative",
        ErrorKind::InvalidArgument,
    ),
    ("Failed to decode invalid", ErrorKind::InvalidArgument),
    (
        "Argument to ASCII is not a structurally valid ASCII string",
        ErrorKind::InvalidArgument,
    ),
    ("Invalid codepoint", ErrorKind::InvalidArgument),
    ("Invalid ASCII value", ErrorKind::InvalidArgument),
    (
        "Invalid input: syntax error while parsing",
        ErrorKind::JsonParse,
    ),
    (
        "Invalid input: attempting to parse an empty input",
        ErrorKind::JsonParse,
    ),
    ("The provided JSON ", ErrorKind::InvalidArgument),
    ("A key cannot be NULL", ErrorKind::InvalidArgument),
    (
        "Failed to parse input timestamp string",
        ErrorKind::InvalidArgument,
    ),
    (
        "Entire timestamp string has been parsed before dealing with format element",
        ErrorKind::InvalidArgument,
    ),
    ("Too many arguments to FORMAT", ErrorKind::InvalidArgument),
    ("Too few arguments to FORMAT", ErrorKind::InvalidArgument),
    (
        "Array inputs are not equal in length",
        ErrorKind::InvalidArgument,
    ),
    (
        "Unexpected NULL element in input array",
        ErrorKind::InvalidArgument,
    ),
    (
        "Cannot compute cosine distance against",
        ErrorKind::InvalidArgument,
    ),
    (
        "Elements in input array to RANGE_BUCKET",
        ErrorKind::InvalidArgument,
    ),
    (
        "UPDATE/MERGE must match at most one source row for each target row",
        ErrorKind::InvalidArgument,
    ),
    ("Bad int64 value", ErrorKind::NumberText),
    ("Bad double value", ErrorKind::NumberText),
    ("Invalid NUMERIC value", ErrorKind::NumberText),
    ("Bad bool value", ErrorKind::BooleanText),
    (
        "Illegal conversion of non-finite floating point number",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid cast of bytes to UTF8 string",
        ErrorKind::InvalidArgument,
    ),
    ("Invalid input to PARSE_NUMERIC", ErrorKind::NumberText),
    ("Adding ", ErrorKind::NumericOverflow),
    ("Subtracting ", ErrorKind::NumericOverflow),
    (
        "TIMESTAMP value is out of allowed range",
        ErrorKind::NumericOverflow,
    ),
    ("Overflow in DATE", ErrorKind::NumericOverflow),
    ("DATE_FROM_UNIX_DATE range is", ErrorKind::NumericOverflow),
    ("Last day of date", ErrorKind::NumericOverflow),
    ("Truncating date", ErrorKind::NumericOverflow),
    ("Truncating to the nearest", ErrorKind::NumericOverflow),
    (
        "Invalid date extracted from timestamp",
        ErrorKind::NumericOverflow,
    ),
    ("Invalid Datetime", ErrorKind::NumericOverflow),
    ("Invalid date: ", ErrorKind::DateText),
    ("Invalid datetime string", ErrorKind::TimestampText),
    ("Invalid time string", ErrorKind::TimeText),
    ("Invalid timestamp: ", ErrorKind::TimestampText),
    ("Invalid timestamp string", ErrorKind::TimestampText),
    ("Timezone is not allowed in", ErrorKind::TimestampText),
    ("Invalid time zone: ", ErrorKind::InvalidArgument),
    ("Interval field", ErrorKind::InvalidArgument),
    ("Interval division by zero", ErrorKind::DivisionByZero),
    (
        "TIMESTAMP +/- INTERVAL is not supported",
        ErrorKind::InvalidArgument,
    ),
    ("Input calculates to invalid", ErrorKind::NumericOverflow),
    ("Bucket for ", ErrorKind::NumericOverflow),
    ("Negative bucket width", ErrorKind::InvalidArgument),
    (
        "Exactly one non-zero INTERVAL part",
        ErrorKind::InvalidArgument,
    ),
    (
        "Only MONTH and DAY parts are allowed",
        ErrorKind::InvalidArgument,
    ),
    ("Bucket width INTERVAL with", ErrorKind::InvalidArgument),
    ("Truncating ", ErrorKind::NumericOverflow),
    ("NET.", ErrorKind::InvalidArgument),
    ("ST_GeogFrom failed:", ErrorKind::InvalidArgument),
    ("ST_GeogFromText failed:", ErrorKind::InvalidArgument),
    ("ST_GeogPoint failed:", ErrorKind::InvalidArgument),
    ("The first argument of NET.", ErrorKind::InvalidArgument),
    ("The second argument of NET.", ErrorKind::InvalidArgument),
    ("Failed to parse input string", ErrorKind::InvalidArgument),
    (
        "Mismatch between format character",
        ErrorKind::InvalidArgument,
    ),
    (
        "Out-of-range datetime field in parsing function",
        ErrorKind::InvalidArgument,
    ),
    (
        "Timezone offset out of valid range",
        ErrorKind::InvalidArgument,
    ),
    (
        "Invalid result from parsing function",
        ErrorKind::NumericOverflow,
    ),
];
/// The recorder's reason for an error the dry run already raised, which does not compile.
pub const COMPILE_REASON: &str = "dryRun";
/// Whether a column `INFORMATION_SCHEMA.COLUMNS` describes has a type BigQuery cannot order as DuckDB's `ORDER BY ALL` does: BigQuery orders no ARRAY, STRUCT, JSON or GEOGRAPHY, and orders RANGE and INTERVAL values otherwise than DuckDB orders the structs and intervals they convert to.
pub const UNORDERABLE_COLUMN: &str = "(STARTS_WITH(data_type, 'ARRAY') OR STARTS_WITH(data_type, 'STRUCT') \
     OR STARTS_WITH(data_type, 'RANGE') OR data_type IN ('JSON', 'GEOGRAPHY', 'INTERVAL'))";
/// A column's key in a table probe's order, ascending with NULL last as in DuckDB.
pub const ORDER_KEY: &str = "FORMAT('`%s` ASC NULLS LAST', column_name)";
/// A FLOAT64 column's keys: NaN after every number and before NULL as in DuckDB, where BigQuery orders it first; then the value.
pub const FLOAT_ORDER_KEY: &str =
    "FORMAT('IS_NAN(`%s`) ASC NULLS LAST, `%s` ASC NULLS LAST', column_name, column_name)";
/// A FLOAT64 column's key after every column's value keys: the sign of a zero, -0.0 first, which DuckDB's probe orders by each column's text after every value.
pub const ZERO_SIGN_KEY: &str = "FORMAT('IEEE_DIVIDE(1, `%s`) ASC NULLS LAST', column_name)";
/// The tables and views of the default dataset, each as `table` or `view`: a clone or snapshot is a table.
pub const TABLES_PROBE_SQL: &str = "SELECT IF(table_type = 'VIEW', 'view', 'table') AS kind, \
     table_name AS name FROM INFORMATION_SCHEMA.TABLES ORDER BY kind, name";
/// The dataset an effect case runs in, which the recorder creates and drops: the one its statements name no dataset in.
pub const DEFAULT_DATASET: &str = "main";
/// The statements an effect case may run, by the parser's node.
pub const EFFECT_STATEMENTS: &[&str] = &[
    "create_table",
    "create_view",
    "create_schema",
    "create_object",
    "drop_table",
    "drop_view",
    "drop_function",
    "drop_object",
    "alter_object",
    "insert",
    "update",
    "delete",
    "merge",
    "truncate",
    "transaction",
    "commit",
    "rollback",
];
/// The kinds of object an effect case's `CREATE`, `DROP` and `ALTER` statements of the parser's generic nodes may act on.
pub const EFFECT_OBJECT_KINDS: &[&str] = &[
    "TABLE",
    "VIEW",
    "SCHEMA",
    "FUNCTION",
    "AGGREGATE FUNCTION",
    "TABLE FUNCTION",
];
/// The one option an effect case may set: a description.
pub const EFFECT_OPTIONS: &[&str] = &["description"];
/// The words of a statement's items that reach a service outside the case.
pub const OUTSIDE_WORDS: &[&str] = &["REMOTE", "WITH CONNECTION"];
/// Functions that read outside the case: another database, an object store, the session's user, or a table's history.
pub const OUTSIDE_FUNCTIONS: &[&str] = &[
    "EXTERNAL_QUERY",
    "EXTERNAL_OBJECT_TRANSFORM",
    "SESSION_USER",
    "APPENDS",
    "CHANGES",
    "VECTOR_SEARCH",
];
/// Function namespaces that reach a model, an object store or a key service.
pub const OUTSIDE_NAMESPACES: &[&str] = &["ML", "AI", "OBJ", "KEYS", "VECTOR_INDEX"];
/// Function namespaces BigQuery defines, which name no dataset.
pub const FUNCTION_NAMESPACES: &[&str] = &[
    "SAFE",
    "NET",
    "HLL_COUNT",
    "KLL_QUANTILES",
    "AEAD",
    "DETERMINISTIC_ENCRYPT",
    "DETERMINISTIC_DECRYPT_BYTES",
    "DETERMINISTIC_DECRYPT_STRING",
];
