//! How Databricks SQL writes values in its results and names its errors.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// The schema containing a new table whose rows the final statement reads back.
pub const CREATE_PRIVATE: &str = "CREATE SCHEMA `s1`";
/// Switch the table probe to that schema.
pub const USE_PRIVATE: &str = "USE SCHEMA `s1`";

/// A date accepted by the legacy parser but rejected by the corrected parser under EXCEPTION.
pub const PARSER_DISAGREEMENT: &str =
    "INCONSISTENT_BEHAVIOR_CROSS_VERSION.PARSE_DATETIME_BY_NEW_PARSER";

/// How the types start whose values compare as Databricks's text rendering.
pub const TEXT_TYPE_STARTS: &[&str] = &[
    "STRING",
    "ARRAY<",
    "MAP<",
    "STRUCT<",
    "VARIANT",
    "INTERVAL",
    "GEOMETRY",
    "GEOGRAPHY",
    "FILE",
];
/// How an instant's year starts when Databricks writes it with a sign: a year before 1 or after 9999.
pub const EXPANDED_YEAR_SIGNS: [char; 2] = ['+', '-'];
/// The fewest digits of a year Databricks writes after a plus sign: one past 9999.
pub const PLUS_YEAR_DIGITS: usize = 5;
/// The fewest digits of a year Databricks writes after a minus sign, before year 1, which Java pads to four.
pub const MINUS_YEAR_DIGITS: usize = 4;
/// The most digits of a signed year read, well past any timestamp either engine holds.
pub const MOST_YEAR_DIGITS: usize = 9;
/// The days of each month in a year that is not a leap year.
pub const MONTH_DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// The sign Databricks writes before a year after 9999.
pub const PLUS_YEAR_SIGN: &str = "+";
/// The sign Databricks writes before a year before 1.
pub const MINUS_YEAR_SIGN: &str = "-";
/// February, the month a leap year lengthens, and the last month a March-based year counts in the year before.
pub const FEBRUARY: i64 = 2;
/// The last hour, minute and second of a time of day.
pub const LAST_HOUR: i64 = 23;
/// The last minute of an hour.
pub const LAST_MINUTE: i64 = 59;
/// The last second of a minute; Databricks writes no leap second.
pub const LAST_SECOND: i64 = 59;
/// The years of the Gregorian calendar between leap years.
pub const LEAP_YEARS: i64 = 4;
/// The years of a century, whose first year is no leap year unless the 400-year cycle's.
pub const CENTURY_YEARS: i64 = 100;
/// The years of the Gregorian calendar's cycle, whose first year is a leap year.
pub const CYCLE_YEARS: i64 = 400;
/// How Databricks marks a nested field that holds no NULL in the recorded rows, which no conversion claims.
pub const NOT_NULL_MARKER: &str = " NOT NULL";
/// How a decimal type starts, before its precision and scale.
pub const DECIMAL_START: &str = "DECIMAL(";
/// How a TIME type with a precision starts.
pub const TIME_START: &str = "TIME(";
/// The most fraction digits a microsecond time holds.
pub const MICROSECOND_DIGITS: u8 = 6;
/// The statement API's Arrow result format, whose cells keep timestamps to the microsecond.
pub const ARROW_STREAM: &str = "ARROW_STREAM";
/// The Arrow zone of `TIMESTAMP` values, which the statement API writes in UTC.
pub const UTC_ZONE: &str = "UTC";
/// What ends the text of a `TIMESTAMP` value, and never a `TIMESTAMP_NTZ` value's.
pub const UTC_SUFFIX: char = 'Z';
/// A true BOOLEAN cell.
pub const TRUE_TEXT: &str = "true";
/// A false BOOLEAN cell.
pub const FALSE_TEXT: &str = "false";
/// What separates a decimal's fraction.
pub const DECIMAL_POINT: char = '.';
/// The error class of a cast from malformed text, whose kind depends on the type cast to.
pub const CAST_INVALID_INPUT: &str = "CAST_INVALID_INPUT";
/// What precedes the type a malformed cast was to, in quotes, in the error's message.
pub const CAST_TARGET_MARKER: &str = "cannot be cast to \"";
/// The kind of a malformed cast by how the type cast to starts; the order puts longer starts first.
pub const TEXT_TARGET_KINDS: &[(&str, ErrorKind)] = &[
    ("TIMESTAMP", ErrorKind::TimestampText),
    ("TIME", ErrorKind::TimeText),
    ("DATE", ErrorKind::DateText),
    ("BOOLEAN", ErrorKind::BooleanText),
    ("TINYINT", ErrorKind::NumberText),
    ("SMALLINT", ErrorKind::NumberText),
    ("INT", ErrorKind::NumberText),
    ("BIGINT", ErrorKind::NumberText),
    ("DECIMAL", ErrorKind::NumberText),
    ("FLOAT", ErrorKind::NumberText),
    ("DOUBLE", ErrorKind::NumberText),
];
/// The kinds of the Databricks messages naming no error class that the case's own SQL raises, by how they open: the JSON reader's, which name the text's first unreadable token or byte.
pub const UNCLASSED_OPENING_KINDS: &[(&str, ErrorKind)] = &[
    ("Unrecognized token '", ErrorKind::JsonParse),
    ("Invalid UTF-8 start byte ", ErrorKind::JsonParse),
];
/// What precedes the error class in the bracket opening a Unity Catalog message, after its request's id.
pub const ERROR_CLASS_FIELD: &str = "ErrorClass=";
/// Only this exact condition identifies competing writes to a single target row.
pub const MULTIPLE_MERGE_MATCHES: &str = "DELTA_MULTIPLE_SOURCE_ROW_MATCHING_TARGET_ROW_IN_MERGE";
/// The Delta CHECK error names both the violated constraint and the offending values.
pub const CHECK_VIOLATION: &str = "[DELTA_VIOLATE_CONSTRAINT_WITH_VALUES]";
/// The kinds of the Databricks error classes a conversion may meet.
pub const ERROR_CLASS_KINDS: &[(&str, ErrorKind)] = &[
    ("DIVIDE_BY_ZERO", ErrorKind::DivisionByZero),
    ("REMAINDER_BY_ZERO", ErrorKind::DivisionByZero),
    ("INTERVAL_DIVIDED_BY_ZERO", ErrorKind::DivisionByZero),
    ("ARITHMETIC_OVERFLOW", ErrorKind::NumericOverflow),
    ("NUMERIC_VALUE_OUT_OF_RANGE", ErrorKind::NumericOverflow),
    ("CAST_OVERFLOW", ErrorKind::NumericOverflow),
    ("INTERVAL_ARITHMETIC_OVERFLOW", ErrorKind::NumericOverflow),
    ("INVALID_INDEX_OF_ZERO", ErrorKind::InvalidArgument),
    (
        "INVALID_ARRAY_INDEX_IN_ELEMENT_AT",
        ErrorKind::InvalidArgument,
    ),
    ("DATETIME_FIELD_OUT_OF_BOUNDS", ErrorKind::InvalidArgument),
    ("INVALID_DATETIME_PATTERN", ErrorKind::InvalidArgument),
    ("INVALID_ARRAY_INDEX", ErrorKind::InvalidArgument),
    ("INVALID_BITMAP_POSITION", ErrorKind::InvalidArgument),
    (
        "COUNTER_DIFF_NEGATIVE_COUNTER_VALUE",
        ErrorKind::InvalidArgument,
    ),
    ("VECTOR_DIMENSION_MISMATCH", ErrorKind::InvalidArgument),
    ("INVALID_PARAMETER_VALUE", ErrorKind::InvalidArgument),
    ("CANNOT_DECODE_URL", ErrorKind::InvalidArgument),
    ("CONVERSION_INVALID_INPUT", ErrorKind::InvalidArgument),
    ("ILLEGAL_DAY_OF_WEEK", ErrorKind::InvalidArgument),
    ("CANNOT_PARSE_TIMESTAMP", ErrorKind::TimestampText),
    ("CANNOT_PARSE_TIME", ErrorKind::TimeText),
    ("INVALID_TIMEZONE", ErrorKind::InvalidArgument),
    ("INVALID_FORMAT", ErrorKind::InvalidArgument),
    ("NULL_MAP_KEY", ErrorKind::InvalidArgument),
    ("DUPLICATED_MAP_KEY", ErrorKind::InvalidArgument),
    ("INVALID_URL", ErrorKind::InvalidArgument),
    ("ILLEGAL_SEQUENCE_BOUNDARIES", ErrorKind::InvalidArgument),
    ("COLLECTION_SIZE_LIMIT_EXCEEDED", ErrorKind::InvalidArgument),
    ("USER_RAISED_EXCEPTION", ErrorKind::UserRaised),
    ("TABLE_OR_VIEW_ALREADY_EXISTS", ErrorKind::ObjectExists),
    ("SCHEMA_ALREADY_EXISTS", ErrorKind::ObjectExists),
    ("CATALOG_ALREADY_EXISTS", ErrorKind::ObjectExists),
    ("VOLUME_ALREADY_EXISTS", ErrorKind::ObjectExists),
    ("ROUTINE_ALREADY_EXISTS", ErrorKind::ObjectExists),
    ("TABLE_OR_VIEW_NOT_FOUND", ErrorKind::ObjectNotFound),
    ("SCHEMA_NOT_FOUND", ErrorKind::ObjectNotFound),
    ("CATALOG_NOT_FOUND", ErrorKind::ObjectNotFound),
    ("UC_VOLUME_NOT_FOUND", ErrorKind::ObjectNotFound),
    ("NO_SUCH_CATALOG_EXCEPTION", ErrorKind::ObjectNotFound),
    ("ROUTINE_NOT_FOUND", ErrorKind::ObjectNotFound),
    ("UNRESOLVED_ROUTINE", ErrorKind::ObjectNotFound),
    ("MALFORMED_RECORD_IN_PARSING", ErrorKind::JsonParse),
    ("INVALID_VARIANT_CAST", ErrorKind::VariantCast),
    ("INVALID_IP_ADDRESS", ErrorKind::InvalidArgument),
    ("WKT_PARSE_ERROR", ErrorKind::InvalidArgument),
    ("EWKT_PARSE_ERROR", ErrorKind::InvalidArgument),
    ("WKB_PARSE_ERROR", ErrorKind::InvalidArgument),
    ("GEOJSON_PARSE_ERROR", ErrorKind::InvalidArgument),
    ("INVALID_CIDR_BLOCK", ErrorKind::InvalidArgument),
    (
        "INVALID_IP_ADDRESS_OR_CIDR_BLOCK",
        ErrorKind::InvalidArgument,
    ),
    ("NOT_SUPPORTED_WITH_DB_SQL", ErrorKind::Unsupported),
    ("TRANSACTION_NOT_SUPPORTED", ErrorKind::Unsupported),
    ("DELTA_OPERATION_NOT_ALLOWED_DETAIL", ErrorKind::Unsupported),
    ("UC_COMMAND_NOT_SUPPORTED", ErrorKind::Unsupported),
    ("UNSUPPORTED_MANAGED_TABLE_CREATION", ErrorKind::Unsupported),
    ("INVALID_TEMP_OBJ_REFERENCE", ErrorKind::Unsupported),
    (
        "DELTA_CANNOT_DROP_BLOOM_FILTER_ON_NON_INDEXED_COLUMN",
        ErrorKind::ObjectNotFound,
    ),
];

/// The statements an effect case may run, by the parser's node: tables and views of the case's schema, their rows, and session variables.
pub const EFFECT_STATEMENTS: &[&str] = &[
    "create_table",
    "create_view",
    "alter_view",
    "alter_table",
    "drop_table",
    "drop_view",
    "insert",
    "update",
    "delete",
    "merge",
    "truncate",
    "comment",
    "declare",
    "cache",
    "uncache",
    "create_function",
    "drop_function",
];
/// What `COMMENT ON` an effect case may comment: a table of the case's schema. A column target parses without its schema, so a qualified column could reach outside the case; a schema, catalog, volume or connection is outside it.
pub const COMMENT_KINDS: &[&str] = &["TABLE"];
/// The `ALTER TABLE` actions an effect case may run, by the parser's name: columns, the name, properties and informational keys; a location, an owner or a partition location reaches outside the case.
pub const ALTER_TABLE_ACTIONS: &[&str] = &[
    "AddColumn",
    "DropColumn",
    "RenameColumn",
    "RenameTable",
    "AlterColumn",
    "SetTableProperties",
    "UnsetTableProperties",
    "AddConstraint",
    "DropConstraint",
    "AddPartition",
    "DropPartition",
    "SetProperty",
];
/// The `ALTER TABLE` action that sets a location, which an effect case may run only on a partition, naming a file of its own volumes.
pub const LOCATION_ACTION: &str = "SetLocation";
/// The partition operations an `ALTER TABLE ... SetProperty` action may run on a case table; a partition's location is outside the case.
pub const PARTITION_PROPERTIES: &[&str] = &["RENAME TO PARTITION", "RECOVER PARTITIONS"];
/// The `ALTER VIEW` actions an effect case may run: renaming it and replacing its query; an owner is outside the case.
pub const ALTER_VIEW_ACTIONS: &[&str] = &["Rename", "AsSelect"];
/// The parser's node of a statement it keeps by its keywords, whose `kind` names it.
pub const UTILITY_NODE: &str = "utility_statement";
/// The statements kept by their keywords that an effect case may run: transactions, dropping a session variable or a temporary table, the collation, maintaining and caching the case's tables, clearing the session's cache and dropping or refreshing its functions.
pub const EFFECT_UTILITIES: &[&str] = &[
    "BEGIN",
    "BEGIN TRANSACTION",
    "BEGIN WORK",
    "COMMIT",
    "ROLLBACK",
    "DROP TEMPORARY VARIABLE",
    "DROP VARIABLE",
    "SET COLLATION",
    "REFRESH TABLE",
    "ANALYZE TABLE",
    "ANALYZE TABLES",
    "ANALYZE TABLES COMPUTE STATISTICS",
    "DROP BLOOMFILTER INDEX ON",
    "REPAIR TABLE",
    "MSCK REPAIR TABLE",
    "DROP TEMPORARY FUNCTION",
    "REFRESH FUNCTION",
    "DROP TEMPORARY TABLE",
    "DROP TEMP TABLE",
    "CACHE SELECT",
    "CLEAR CACHE",
];
/// The statements kept by their keywords that create, refresh, alter or drop a materialized view, which an effect case may run on one in its own schema over its own tables; each starts or stops a pipeline the recorder removes when the case ends.
pub const MATERIALIZED_VIEW_UTILITIES: &[&str] = &[
    "CREATE MATERIALIZED VIEW",
    "CREATE OR REPLACE MATERIALIZED VIEW",
    "REFRESH MATERIALIZED VIEW",
    "ALTER MATERIALIZED VIEW",
    "DROP MATERIALIZED VIEW",
];
/// The options a materialized view statement may give without a value: existence checks, a full and synchronous refresh, the refresh policy and dropping a schedule, and the units of a schedule; an asynchronous refresh, a cron schedule, properties, tags, row filters and owners are refused.
pub const MATERIALIZED_VIEW_OPTIONS: &[&str] = &[
    "IF NOT EXISTS",
    "IF EXISTS",
    "FULL",
    "SYNC",
    "DROP SCHEDULE",
    "REFRESH POLICY AUTO",
    "REFRESH POLICY FULL",
    "REFRESH POLICY INCREMENTAL",
    "REFRESH POLICY INCREMENTAL STRICT",
    "HOUR",
    "HOURS",
    "DAY",
    "DAYS",
    "WEEK",
    "WEEKS",
];
/// The options a materialized view statement may give with a value: its query, which is judged as any statement's, and a schedule every so many units.
pub const MATERIALIZED_VIEW_VALUED_OPTIONS: &[&str] =
    &["AS", "ADD SCHEDULE EVERY", "ALTER SCHEDULE EVERY"];
/// The statements kept by their keywords whose `IN` or `FROM` operand names the schema they run on, which must be one the case creates; without one they run on the case's current schema.
pub const CURRENT_SCHEMA_UTILITIES: &[&str] =
    &["ANALYZE TABLES", "SHOW VOLUMES", "SHOW VOLUMES DROPPED"];
/// The path within an operand of a statement kept by its keywords to the schema an `IN` or `FROM` operand names.
pub const SCHEMA_OPERAND_PATH: [&str; 2] = ["property", "value"];
/// The words of a statement's operand that name a schema other than the current one.
pub const SCHEMA_OPERANDS: &[&str] = &["IN", "FROM"];
/// The parser's node of `SET`, whose items each name a setting or, with a `kind`, a session variable.
pub const SET_NODE: &str = "set_statement";
/// The settings an effect case may set, compared without case: the time zone, spelled either way.
pub const EFFECT_SETTINGS: &[&str] = &[
    "TIME ZONE",
    "TIMEZONE",
    "ANSI_MODE",
    "LEGACY_TIME_PARSER_POLICY",
    "MAX_PARTITION_BYTES",
    "MAX_FILE_PARTITION_BYTES",
    "USE_CACHED_RESULT",
    "QUERY_TAGS",
    "STATEMENT_TIMEOUT",
];
/// The settings a statement under test of a case recording returned rows may read with a bare `SET`, compared without case: the query tags, which hold only what the case's own session set.
pub const READ_SETTINGS: &[&str] = &["QUERY_TAGS"];
/// The bare `SET` that lists every setting with its meaning; it and `SET` alone list the warehouse's settings, so only a case not recording returned rows may run them.
pub const SETTINGS_LIST: &str = "-v";
/// The parser's node of `RESET`, whose `name` is the one setting it resets; without one it resets every setting.
pub const RESET_NODE: &str = "reset_statement";
/// The parser's node of `USE`, whose `parts` are the catalog and schema it switches to.
pub const USE_NODE: &str = "use";
/// The parser's node of `ALTER SCHEMA`, `ALTER DATABASE` and their kind, whose `action` names what it changes.
pub const ALTER_OBJECT_NODE: &str = "alter_object";
/// The actions `ALTER SCHEMA` may run on a schema the case creates: its properties, collation, predictive optimization and retention; an owner, a managed location or tags are outside the case.
pub const SCHEMA_ACTIONS: &[&str] = &[
    "SET DBPROPERTIES",
    "UNSET DBPROPERTIES",
    "DEFAULT COLLATION",
    "ENABLE PREDICTIVE OPTIMIZATION",
    "DISABLE PREDICTIVE OPTIMIZATION",
    "INHERIT PREDICTIVE OPTIMIZATION",
    "SET RETAIN DROPPED TO",
];
/// The options a schema or catalog the case creates may carry besides properties: its comment and default collation; a location, a share or options reach outside the case.
pub const NAMESPACE_OPTIONS: &[&str] = &["COMMENT", "DEFAULT COLLATION"];
/// The schema property keys a case may not set or unset, compared without case: the owner and the location, which name a person or storage outside the case.
pub const RESERVED_PROPERTY_KEYS: &[&str] = &["owner", "location", "path"];
/// What a schema or table property or table option value may not hold, compared in lower case: an address, a URI such as `s3://`, `abfss://` or `gs://`, or a `dbfs:` path.
pub const IDENTIFYING_PROPERTY_TEXT: &[&str] = &["@", ":/", "dbfs:"];
/// What starts a value that is a path, which a schema property or table option may not hold.
pub const PATH_START: char = '/';
/// The parser's node of `OPTIONS (...)` on `CREATE TABLE`, which a case may give only a Delta table, each key and value as a schema property's.
pub const OPTIONS_PROPERTY: &str = "options_property";
/// The table properties `CREATE TABLE` may carry: Delta's format, partition and clustering columns, and TBLPROPERTIES; a location or another format reaches files outside the case.
pub const TABLE_PROPERTIES: &[&str] = &[
    FORMAT_PROPERTY,
    "partitioned_by_property",
    "cluster_by_columns_property",
    "properties",
];
/// The parser's node of `USING format`, the one property whose value the allow-list also checks.
pub const FORMAT_PROPERTY: &str = "file_format_property";
/// The one file format a table of an effect case may use with `USING`.
pub const TABLE_FORMAT: &str = "DELTA";
/// The Hive file formats a table of an effect case may use with `STORED AS`, in its own schema and without a location.
pub const HIVE_FORMATS: &[&str] = &[
    "TEXTFILE",
    "SEQUENCEFILE",
    "RCFILE",
    "ORC",
    "PARQUET",
    "AVRO",
];
/// The parser's node of `ROW FORMAT DELIMITED`, which a Hive-format table may give without a SerDe class.
pub const ROW_FORMAT_PROPERTY: &str = "row_format_delimited_property";
/// The parser's nodes of a function call: a plain call, and one with an aggregate's DISTINCT, ORDER BY or FILTER.
pub const CALL_NODES: &[&str] = &["function", "aggregate_function"];
/// The functions an effect case may call, by name: built-ins that read only their arguments, and `current_timezone` and the time functions, which read only their arguments and the session's time zone; any other may read files, secrets, the caller's identity or the workspace.
pub const EFFECT_FUNCTIONS: &[&str] = &[
    "abs",
    "lower",
    "upper",
    "length",
    "concat",
    "substr",
    "round",
    "mod",
    "coalesce",
    "array",
    "current_timezone",
    "from_unixtime",
    "timestamp_seconds",
    "timestamp",
    "hour",
    "to_date",
    "read_files",
    "stream",
];
/// The alias a table-rows probe gives its table, so it orders by the whole row; no case names a column so.
pub const PROBE_ROW_ALIAS: &str = "sqlbabel_probe_row";
/// The case schema's tables and views, as DuckDB's probe lists those of its main schema: kind, name and comment.
pub const TABLES_PROBE_SQL: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name, comment FROM information_schema.tables WHERE table_schema = current_schema() ORDER BY 1, 2";
/// The case schema's tables and views as `TABLES_PROBE_SQL` reads them, the schema named by the recorder's mark in place of the session's current one, which a `USE` moves.
pub const QUALIFIED_TABLES_PROBE_SQL: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name, comment FROM information_schema.tables WHERE table_schema = '{{case_schema}}' ORDER BY 1, 2";
/// The case schema's tables and views as `QUALIFIED_TABLES_PROBE_SQL` reads them, read from the home catalog's information schema by the recorder's mark, in place of the current catalog's, which `USE CATALOG` moves.
pub const CATALOG_QUALIFIED_TABLES_PROBE_SQL: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name, comment FROM {{home_catalog}}.information_schema.tables WHERE table_schema = '{{case_schema}}' ORDER BY 1, 2";
/// How a pending probe of a case that runs `USE` names the schema the case runs in; the recorder writes that schema's name in its place.
pub const CASE_SCHEMA_MARK: &str = "{{case_schema}}";
/// The time zone, as DuckDB's probe reads it.
pub const SESSION_PROBE_SQL: &str = "SELECT 'timezone' AS name, current_timezone() AS value";
/// The one setting a session probe reads.
pub const TIME_ZONE_SETTING: &str = "timezone";

/// How the pending statements of a Databricks effect case mark a schema or catalog it names as its own, `{}` standing for `s<n>` or `c<n>`; the recorder writes the name it created in its place.
pub const CASE_NAME_MARK: &str = "{{{}}}";
/// A name the parser reads wherever `s<n>` or `c<n>` stands, written in its place to find where the parser puts that name.
pub const PROBE_NAME: &str = "sqbcaseprobe";
/// The fields of a name that hold its qualifiers: the schema and the catalog.
pub const QUALIFIER_FIELDS: &[&str] = &["schema", "catalog"];
/// The kinds of `DESCRIBE` and `ALTER` whose target is a schema or a catalog.
pub const NAMESPACE_DESCRIBE_KINDS: &[&str] = &["SCHEMA", "DATABASE", "NAMESPACE", "CATALOG"];
/// The parser's node of a `BEGIN ... END` block, which an effect case runs only `ATOMIC`, of plain statements.
pub const SCRIPTING_BLOCK_NODE: &str = "scripting_block";
/// The keywords of `EXECUTE IMMEDIATE`, which an effect case runs only of one string literal, its statement judged and marked as the case's own.
pub const EXECUTE_IMMEDIATE: &str = "EXECUTE IMMEDIATE";
/// The path from a `BEGIN ATOMIC` body item to the plain statement it runs.
pub const BLOCK_STATEMENT_POINTER: &str = "/sql/statement";
/// The parser's type of a string literal, the one operand `EXECUTE IMMEDIATE` may run.
pub const STRING_LITERAL: &str = "string";
/// The node of `CREATE FUNCTION`, whose function a case may call once it creates it.
pub const CREATE_FUNCTION_NODE: &str = "create_function";
/// The body of a SQL function, `RETURN` an expression or a query; any other body is code in another language or a class.
pub const SQL_FUNCTION_BODY: &str = "Return";
/// The language of a SQL function, compared without case; a function written without one is SQL too.
pub const SQL_LANGUAGE: &str = "SQL";
/// What names a function a case creates and calls, followed by an optional number: no built-in function is named so, so a call never reaches one instead.
pub const CASE_FUNCTION_PREFIX: &str = "f";
/// What `SHOW` lists the case's own functions; a qualified name or a dotted pattern after it reaches another schema's.
pub const USER_FUNCTIONS_LIST: &str = "USER FUNCTIONS";
/// What separates the parts of a qualified name, in a pattern or a name the parser keeps as one text.
pub const NAME_SEPARATOR: char = '.';
/// The kind of `USE` and `SET CATALOG` that moves to a catalog, after which the probes name the home catalog and the case's schema.
pub const USE_CATALOG_KIND: &str = "Catalog";
/// What starts the name of a catalog a case creates, `c<n>`, the only catalog `USE CATALOG` may move to.
pub const CASE_CATALOG_PREFIX: char = 'c';
/// How a pending probe of a case that moves to another catalog names the catalog the case runs in; the recorder writes that catalog's name in its place.
pub const HOME_CATALOG_MARK: &str = "{{home_catalog}}";
/// What starts the name of a schema a case creates, `s<n>`, the only schema `USE` may move to.
pub const CASE_SCHEMA_PREFIX: char = 's';
/// The node of `CREATE TABLE`, whose `CLONE` form a case recording returned rows may not run.
pub const CREATE_TABLE_NODE: &str = "create_table";
/// The parser's node of `CREATE SCHEMA` and `CREATE DATABASE`, whose last name part is the schema it creates.
pub const CREATE_SCHEMA_NODE: &str = "create_schema";
/// The key of a statement's first operand in the path to a node, where a statement kept by its keywords names its catalog.
pub const FIRST_OPERAND: &str = "0";
/// The statements kept by their keywords whose first operand names a catalog.
pub const NAMESPACE_UTILITIES: &[&str] = &["CREATE CATALOG", "DROP CATALOG"];
/// What `SHOW` lists where its pattern matches schema or catalog names.
pub const LIKE_PATTERN_LISTS: &[&str] = &["SCHEMAS", "DATABASES", "CATALOGS"];
/// What opens a mark in a pending statement, which a case's own text never holds.
pub const MARK_OPENING: &str = "{{";
/// What `SHOW` an effect case recording returned rows may run: lists of the case's own tables, views, columns and functions, and of its own schemas and catalogs through a pattern naming one; `SHOW FUNCTIONS` lists the built-ins of the warehouse's release too.
pub const SHOW_LISTS: &[&str] = &[
    "TABLES",
    "VIEWS",
    "COLUMNS",
    "SCHEMAS",
    "DATABASES",
    "CATALOGS",
    "USER FUNCTIONS",
    "TABLE EXTENDED",
    "CREATE TABLE",
];
/// What `DESCRIBE` an effect case recording returned rows may run, not extended: a table's columns and a query's; an extended table's description reads its owner and storage, which no receipt normalises.
pub const DESCRIBE_KINDS: &[&str] = &["TABLE", "QUERY"];
/// What else `DESCRIBE` an effect case recording returned rows may run, extended or not, of a schema, catalog or function the case creates: the owner, location, times and catalog text they return are normalised in the receipt, as `LISTED_FACT_KEYS` names them.
pub const FACT_DESCRIBE_KINDS: &[&str] =
    &["SCHEMA", "DATABASE", "NAMESPACE", "CATALOG", "FUNCTION"];
/// The kind of `DESCRIBE` whose target is a function.
pub const FUNCTION_DESCRIBE_KIND: &str = "FUNCTION";
/// The statements kept by their keywords that an effect case may run on scratch objects of its own schema: volumes and the files in them, the policies of its tables, a temporary view over its files, and streaming tables over its tables, each judged by the options it gives and the paths it names.
pub const SCRATCH_UTILITIES: &[&str] = &[
    "SHOW POLICIES ON",
    "CREATE VOLUME",
    "ALTER VOLUME",
    "DROP VOLUME",
    "UNDROP VOLUME WITH ID",
    "SHOW VOLUMES",
    "SHOW VOLUMES DROPPED",
    "LIST",
    "PUT",
    "GET",
    "REMOVE",
    "REFRESH",
    "CREATE TEMPORARY VIEW",
    "CREATE STREAMING TABLE",
    "CREATE OR REFRESH STREAMING TABLE",
    "ALTER STREAMING TABLE",
];
/// The statement kept by its keywords that lists the policies of a table or a schema.
pub const POLICY_LISTING: &str = "SHOW POLICIES ON";
/// The options of a scratch statement that reach outside the case, matched within an option's words: an owner, a location, a credential, a catalog, a row filter's principals or the metastore.
pub const SCRATCH_REFUSED_OPTIONS: &[&str] = &[
    "OWNER",
    "LOCATION",
    "CREDENTIAL",
    "CATALOG",
    "METASTORE",
    "GRANT",
];
/// The kind of `DESCRIBE` and `UNDROP` whose target is a volume, which a case not recording returned rows may run: a volume's description names its owner.
pub const SCRATCH_DESCRIBE_KIND: &str = "VOLUME";
/// What `SHOW` an effect case not recording returned rows may run on its own tables: their extended description names their storage.
pub const SCRATCH_SHOW_LIST: &str = "TABLE EXTENDED";
/// How a case names its own volumes' files: the root of the case schema's volumes, written with the catalog and schema a receipt writes, followed by `v<n>` and the file's path; the recorder writes the run's catalog and schema in their place.
pub const VOLUME_ROOT: &str = "/Volumes/<home_catalog>/<case_schema>/";
/// What starts the name of a volume a case creates and names in a path.
pub const VOLUME_PREFIX: char = 'v';
/// How a case names a file of the recorder's staging directory, the one local directory `PUT` and `GET` may read and write; after the setup, the recorder writes there, as `<table>.csv`, the rows of each table the setup creates and the statements name so.
pub const STAGING_ROOT: &str = "<staging>/";
/// The functions whose first argument is a file path, which an effect case gives as one string literal.
pub const FILE_FUNCTIONS: &[&str] = &["read_files"];
/// The statements kept by their keywords whose operands are file paths, each given as one string literal.
pub const FILE_UTILITIES: &[&str] = &["LIST", "PUT", "GET", "REMOVE"];
/// The keywords of `PUT` and `GET` that name the file they write, a path given as one string literal.
pub const FILE_TARGETS: &[&str] = &["INTO", "TO"];
/// The `COPY INTO` options that select files inside the source, each read relative to it.
pub const COPY_FILE_PARAMS: &[&str] = &["FILES", "PATTERN"];
/// The path part that climbs to the parent directory, which no `FILES` or `PATTERN` value may hold.
pub const PARENT_PART: &str = "..";
/// The option of `INSERT OVERWRITE DIRECTORY` that names the directory when no path follows `DIRECTORY`.
pub const PATH_OPTION: &str = "path";
/// The setting that sets the function search path.
pub const PATH_SETTING: &str = "PATH";
/// The elements the function search path may hold: the system's functions and the current schema's.
pub const PATH_ELEMENTS: &[&str] = &[
    "SYSTEM_PATH",
    "DEFAULT_PATH",
    "CURRENT_SCHEMA",
    "CURRENT_PATH",
    "PATH",
];
/// What starts the class of a Hive built-in function, the one class `CREATE FUNCTION ... AS` may name.
pub const HIVE_UDF_PREFIX: &str = "org.apache.hadoop.hive.ql.udf.";
/// The column mask operations an `ALTER TABLE ... SetProperty` action may run on a case table, its mask a function the case creates.
pub const MASK_PROPERTIES: &[&str] = &["COLUMN SET MASK", "COLUMN DROP MASK"];
/// The corresponding strict Databricks seed access, restricted to index zero on an empty array.
pub(crate) const EMPTY_SEED: &str =
    "[INVALID_ARRAY_INDEX] The index 0 is out of bounds. The array has 0 elements.";
