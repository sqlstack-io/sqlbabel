//! How PostgreSQL writes values in its text output and names its errors.

use crate::cases::models::CatalogueKind;
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// How a recorded `NUMERIC` type starts before its precision and scale.
pub const NUMERIC_START: &str = "NUMERIC(";
/// The recorded type of an unconstrained `NUMERIC` read at its widest value's scale, which the comparator may match with a wider DuckDB scale.
pub const UNCONSTRAINED_NUMERIC_START: &str = "UNCONSTRAINED NUMERIC(";
/// The unconstrained `NUMERIC` type, whose values keep the scale they were computed with.
pub const NUMERIC_TYPE: &str = "NUMERIC";
/// The most digits a decimal Arrow holds.
pub const MAX_DECIMAL_DIGITS: u8 = 38;
/// The recorded types whose values compare as PostgreSQL's text output: `json` and `jsonb` as written, arrays as `{...}` lists, `timetz` with its offset, `record` as its parenthesised fields, `void`, what `pg_sleep` returns, as the empty text, the geometric types as their points, `money` with its currency sign, `"char"` as its one byte, the network types as their addresses, the range and multirange types as their bounds, WAL locations, transaction IDs and snapshots as PostgreSQL writes them, text-search vectors and queries as their lexemes, and xml as its text.
pub const TEXT_TYPES: &[&str] = &[
    "TEXT",
    "NAME",
    "UUID",
    "BIT",
    "VARBIT",
    "REGTYPE",
    "INTERVAL",
    "JSON",
    "JSONB",
    "_TEXT",
    "_INT4",
    "_NAME",
    "VOID",
    "TIMETZ",
    "RECORD",
    "POINT",
    "LSEG",
    "LINE",
    "BOX",
    "PATH",
    "POLYGON",
    "CIRCLE",
    "MONEY",
    "CHAR",
    "INET",
    "CIDR",
    "MACADDR",
    "MACADDR8",
    "INT4RANGE",
    "INT8RANGE",
    "NUMRANGE",
    "DATERANGE",
    "TSRANGE",
    "TSTZRANGE",
    "INT4MULTIRANGE",
    "INT8MULTIRANGE",
    "NUMMULTIRANGE",
    "DATEMULTIRANGE",
    "TSMULTIRANGE",
    "TSTZMULTIRANGE",
    "PG_LSN",
    "XID8",
    "PG_SNAPSHOT",
    "TXID_SNAPSHOT",
    "TSVECTOR",
    "TSQUERY",
    "XML",
];
/// How the text types with a length start.
pub const TEXT_TYPE_STARTS: &[&str] = &["VARCHAR", "BPCHAR", "BIT(", "VARBIT("];
/// The timestamp types, written in UTC with a `+00` offset when zoned.
pub const TIMESTAMP_TYPES: &[(&str, bool)] = &[("TIMESTAMP", false), ("TIMESTAMPTZ", true)];
/// The Arrow zone of `TIMESTAMPTZ` values, which the pinned session writes in UTC.
pub const UTC_ZONE: &str = "UTC";
/// What ends the text of a `TIMESTAMPTZ` value in the UTC session.
pub const UTC_OFFSET: &str = "+00";
/// A true BOOLEAN cell.
pub const TRUE_TEXT: &str = "t";
/// A false BOOLEAN cell.
pub const FALSE_TEXT: &str = "f";
/// What separates a decimal's fraction.
pub const DECIMAL_POINT: char = '.';
/// PostgreSQL's text for the special float values, and the values they are.
pub const SPECIAL_FLOATS: &[(&str, f64)] = &[
    ("NaN", f64::NAN),
    ("Infinity", f64::INFINITY),
    ("-Infinity", f64::NEG_INFINITY),
];
/// PostgreSQL's text for the infinite dates and timestamps, and whether each is the later one; DuckDB holds them as its type's largest and its negated largest value.
pub const INFINITE_TEXTS: &[(&str, bool)] = &[("infinity", true), ("-infinity", false)];
/// What ends the text of a date or timestamp before the year 1.
pub const BC_SUFFIX: &str = " BC";
/// The end of the day, which a PostgreSQL `time` may hold.
pub const END_OF_DAY_TEXT: &str = "24:00:00";
/// Microseconds in a day, the `time` the end of the day is.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;
/// February, the last month the civil-to-days count reckons in the year before.
pub const FEBRUARY: i64 = 2;
/// The fields of a timestamp's clock, `HH:MM:SS`, and the digits each has.
pub const CLOCK_FIELDS: usize = 3;
pub const CLOCK_FIELD_DIGITS: usize = 2;
/// The most fraction digits of a second PostgreSQL writes.
pub const MICROSECOND_DIGITS: usize = 6;
/// The hours of a day, minutes of an hour and seconds of a minute.
pub const HOURS_PER_DAY: i64 = 24;
pub const MINUTES_PER_HOUR: i64 = 60;
pub const SECONDS_PER_MINUTE: i64 = 60;
/// The SQLSTATE of input text a type does not read, whose kind depends on the type.
pub const INPUT_SYNTAX_SQLSTATE: &str = "22P02";
/// What precedes the type read in an input syntax error's message.
pub const INPUT_TYPE_MARKER: &str = "invalid input syntax for type ";
/// The kind of malformed input by the type read.
pub const INPUT_TYPE_KINDS: &[(&str, ErrorKind)] = &[
    ("smallint", ErrorKind::NumberText),
    ("integer", ErrorKind::NumberText),
    ("bigint", ErrorKind::NumberText),
    ("numeric", ErrorKind::NumberText),
    ("real", ErrorKind::NumberText),
    ("double precision", ErrorKind::NumberText),
    ("boolean", ErrorKind::BooleanText),
    ("date", ErrorKind::DateText),
    ("time", ErrorKind::TimeText),
    ("timestamp", ErrorKind::TimestampText),
    ("timestamp with time zone", ErrorKind::TimestampText),
    ("time with time zone", ErrorKind::TimeText),
    ("interval", ErrorKind::InvalidArgument),
    ("json", ErrorKind::JsonParse),
    ("uuid", ErrorKind::InvalidArgument),
    ("point", ErrorKind::InvalidArgument),
    ("lseg", ErrorKind::InvalidArgument),
    ("line", ErrorKind::InvalidArgument),
    ("box", ErrorKind::InvalidArgument),
    ("path", ErrorKind::InvalidArgument),
    ("polygon", ErrorKind::InvalidArgument),
    ("circle", ErrorKind::InvalidArgument),
    ("money", ErrorKind::InvalidArgument),
    ("pg_lsn", ErrorKind::InvalidArgument),
    ("xid8", ErrorKind::InvalidArgument),
    ("pg_snapshot", ErrorKind::InvalidArgument),
    ("inet", ErrorKind::InvalidArgument),
    ("cidr", ErrorKind::InvalidArgument),
    ("macaddr", ErrorKind::InvalidArgument),
    ("macaddr8", ErrorKind::InvalidArgument),
];
/// Input syntax errors whose message names the type without quoting the input, and their kinds.
pub const INPUT_SYNTAX_MESSAGES: &[(&str, ErrorKind)] =
    &[("invalid input syntax for type json", ErrorKind::JsonParse)];
/// Input syntax errors which name no type, by how the message starts: a `text[]` path's key where a jsonb path edit reaches an array, array text `array_in` cannot read, range or multirange text the range readers cannot read, text that is no label of an enum type, a line whose A and B are both zero, cidr text with bits set right of its mask, and text whose fields a `to_date` or `to_timestamp` template rejects: no number where one is read, too short for a field read to its width, or one field read twice with two values.
pub const INPUT_SYNTAX_PREFIXES: &[(&str, ErrorKind)] = &[
    ("path element at position ", ErrorKind::InvalidArgument),
    ("malformed array literal", ErrorKind::InvalidArgument),
    ("malformed range literal", ErrorKind::InvalidArgument),
    ("malformed multirange literal", ErrorKind::InvalidArgument),
    ("invalid input value for enum ", ErrorKind::InvalidArgument),
    ("invalid line specification", ErrorKind::InvalidArgument),
    ("invalid cidr value: ", ErrorKind::InvalidArgument),
    ("invalid value \"", ErrorKind::DateText),
    ("source string too short for \"", ErrorKind::DateText),
    ("conflicting values for \"", ErrorKind::DateText),
];
/// The SQLSTATE of date and time input text a type does not read, named by the type like malformed input.
pub const DATETIME_SYNTAX_SQLSTATE: &str = "22007";
/// The SQLSTATE of a date or time out of range, whose kind depends on the message.
pub const DATETIME_RANGE_SQLSTATE: &str = "22008";
/// The kinds of a date or time out of range by how the message starts: a field PostgreSQL's input rejects, which it names no type for, including a template field's number beyond an integer, a result beyond the type, or an argument a function rejects.
pub const DATETIME_RANGE_KINDS: &[(&str, ErrorKind)] = &[
    ("date/time field value out of range", ErrorKind::DateText),
    ("date field value out of range", ErrorKind::DateText),
    ("time field value out of range", ErrorKind::TimeText),
    ("value for \"", ErrorKind::DateText),
    ("date out of range", ErrorKind::NumericOverflow),
    ("timestamp out of range", ErrorKind::NumericOverflow),
    ("interval out of range", ErrorKind::NumericOverflow),
    ("origin out of range", ErrorKind::NumericOverflow),
    (
        "stride must be greater than zero",
        ErrorKind::InvalidArgument,
    ),
    ("timestamp cannot be NaN", ErrorKind::InvalidArgument),
];
/// The SQLSTATE of a feature PostgreSQL does not support, whose kind depends on the message.
pub const UNSUPPORTED_SQLSTATE: &str = "0A000";
/// The kinds of an unsupported feature by how the message starts: an argument value a function rejects as it runs.
pub const UNSUPPORTED_KINDS: &[(&str, ErrorKind)] = &[
    (
        "timestamps cannot be binned into intervals containing months or years",
        ErrorKind::InvalidArgument,
    ),
    ("encoding conversion from", ErrorKind::InvalidArgument),
    (
        "could not determine row type for result of",
        ErrorKind::InvalidArgument,
    ),
];
/// The kinds of the SQLSTATEs a conversion may meet.
pub const SQLSTATE_KINDS: &[(&str, ErrorKind)] = &[
    ("22012", ErrorKind::DivisionByZero),
    ("22003", ErrorKind::NumericOverflow),
    ("2201E", ErrorKind::InvalidArgument),
    ("2201F", ErrorKind::InvalidArgument),
    ("2201G", ErrorKind::InvalidArgument),
    ("22023", ErrorKind::InvalidArgument),
    ("22000", ErrorKind::InvalidArgument),
    ("22011", ErrorKind::InvalidArgument),
    ("22014", ErrorKind::InvalidArgument),
    ("22016", ErrorKind::InvalidArgument),
    ("2202E", ErrorKind::InvalidArgument),
    ("22025", ErrorKind::InvalidArgument),
    ("22021", ErrorKind::InvalidArgument),
    ("22P05", ErrorKind::InvalidArgument),
    ("21000", ErrorKind::InvalidArgument),
    ("22004", ErrorKind::InvalidArgument),
    ("22030", ErrorKind::InvalidArgument),
    ("22038", ErrorKind::InvalidArgument),
    ("2200F", ErrorKind::InvalidArgument),
    ("2200L", ErrorKind::InvalidArgument),
    ("2200S", ErrorKind::InvalidArgument),
    ("2200T", ErrorKind::InvalidArgument),
    ("22001", ErrorKind::StringTooLong),
    ("23505", ErrorKind::ConstraintViolation),
    ("23502", ErrorKind::ConstraintViolation),
    ("42P01", ErrorKind::Compilation),
];

/// The statement kinds an effect case may run, as the PostgreSQL parser names them; any other is refused.
pub const EFFECT_STATEMENTS: &[&str] = &[
    "create_table",
    "create_view",
    "insert",
    "update",
    "delete",
    "merge",
    "truncate",
    "prepare",
    "execute",
];
/// The object kinds an effect case may create, alter, drop or comment on: `create_object`, `alter_object`, `drop_object` and `comment` nodes.
pub const EFFECT_OBJECTS: &[(&str, &[&str])] = &[
    (
        "create_object",
        &["INDEX", "SEQUENCE", "SCHEMA", "TYPE", "DOMAIN", "COLLATION"],
    ),
    (
        "alter_object",
        &[
            "TABLE",
            "VIEW",
            "INDEX",
            "SEQUENCE",
            "TYPE",
            "FUNCTION",
            "ROUTINE",
            "DOMAIN",
            "COLLATION",
            "MATERIALIZED VIEW",
        ],
    ),
    (
        "drop_object",
        &[
            "TABLE",
            "VIEW",
            "INDEX",
            "SEQUENCE",
            "SCHEMA",
            "TYPE",
            "FUNCTION",
            "ROUTINE",
            "DOMAIN",
            "COLLATION",
            "MATERIALIZED VIEW",
        ],
    ),
    ("comment", &["TABLE", "VIEW", "COLUMN"]),
];
/// The object kind of a column comment, whose name ends with the column after its relation.
pub const COLUMN_KIND: &str = "COLUMN";
/// The utility statements an effect case may run: transactions, prepared statements, SET, RESET and SHOW of a named setting, REFRESH of a materialized view, and cursors, which live only in the case's own session.
pub const EFFECT_UTILITIES: &[&str] = &[
    "BEGIN",
    "START TRANSACTION",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
    "ROLLBACK TO",
    "DEALLOCATE",
    "DISCARD",
    "SET",
    "SHOW",
    "REFRESH MATERIALIZED VIEW",
    "DECLARE CURSOR",
    "FETCH",
    "MOVE",
    "CLOSE",
];
/// The settings an effect case may SET, RESET or SHOW, each changing only how its own session reads or writes values; never a role or an authorization, and the path only as [`SEARCH_PATH_SETTING`] allows.
pub const EFFECT_SETTINGS: &[&str] = &[
    "client_encoding",
    "timezone",
    "datestyle",
    "intervalstyle",
    "extra_float_digits",
    "bytea_output",
];
/// The setting `SET NAMES` changes, the encoding the server reads the client's text in and writes its own.
pub const CLIENT_ENCODING_SETTING: &str = "client_encoding";
/// PostgreSQL's names of UTF-8, as it reads an encoding name: lower case, every character but letters and digits dropped.
pub const UTF8_ENCODING_NAMES: &[&str] = &["utf8", "unicode"];
/// The probes whose queries name no relation or type through the search path: they read the catalogue by name or the session.
pub const PATH_FREE_PROBES: &[CatalogueKind] = &[
    CatalogueKind::Tables,
    CatalogueKind::Sequences,
    CatalogueKind::Indexes,
    CatalogueKind::Session,
];
/// The words a SET statement opens with that name one setting: `SET` and `RESET`, never `RESET ALL`.
pub const SETTING_VERBS: &[&str] = &["SET", "RESET"];
/// The alterations that reach outside the case's objects: owners, tablespaces and other schemas.
pub const OUTSIDE_ALTERATIONS: &[&str] = &["OWNER TO", "SET TABLESPACE", "SET SCHEMA"];
/// The functions an effect case may call, by name: the sequence functions, built-ins that read only their arguments, `pg_typeof`, which names its argument's type, `extract`, which reads a field of its argument, `current_time` and `localtime`, which read the transaction's start in the session's zone and may reach a result only as `CLOCK_FUNCTIONS` says, `enum_first`, `enum_last` and `enum_range`, which read only the enum type of their argument, one the case creates, the `populate_record` functions, which read only their JSON argument and the row type of their first, a table the case creates, `setseed` and `random`, which touch only the session's own generator, `lastval`, which reads only the session's own last nextval, `set_config` of the time zone alone, which changes only the session's own zone, and `current_setting` of the time zone alone, which reads it; any other may run SQL text or reach objects by a name in a string, `set_config` of any other setting, such as the search path, changes how names resolve, and `current_setting` of any other may read the server's own state.
pub const EFFECT_FUNCTIONS: &[&str] = &[
    "nextval",
    "currval",
    "abs",
    "lower",
    "upper",
    "length",
    "concat",
    "substr",
    "round",
    "trunc",
    "mod",
    "setseed",
    "random",
    "setval",
    "lastval",
    "set_config",
    "current_setting",
    "pg_typeof",
    "enum_first",
    "enum_last",
    "enum_range",
    "json_populate_record",
    "jsonb_populate_record",
    "json_populate_recordset",
    "jsonb_populate_recordset",
    "jsonb_populate_record_valid",
    "current_time",
    "localtime",
    "extract",
];
/// The clock readings an effect case may call, which differ between the engines' clocks and so may reach a result only through `CLOCK_SHIELDS`, `extract` of a `ZONE_FIELDS` field, or an equality of two of them.
pub const CLOCK_FUNCTIONS: &[&str] = &["current_time", "localtime"];
/// The functions whose result a clock reading in their arguments cannot change: `pg_typeof`, which names its argument's type.
pub const CLOCK_SHIELDS: &[&str] = &["pg_typeof"];
/// The function reading a field of a value, which hides a clock reading's time when the field is one of `ZONE_FIELDS`.
pub const FIELD_FUNCTION: &str = "extract";
/// The fields of a `time with time zone` that read only its offset, which the session's zone fixes.
pub const ZONE_FIELDS: &[&str] = &["timezone", "timezone_hour", "timezone_minute"];
/// The node of an equality, whose two clock readings within one statement are the same instant.
pub const EQUALITY_NODE: &str = "eq";
/// The node of a cast, which a clock reading on either side of an equality may carry.
pub const CAST_NODE: &str = "cast";
/// The function changing a setting from a query, which an effect case may call only on the setting below, named by a plain string literal as its first argument.
pub const SETTING_FUNCTION: &str = "set_config";
/// The function reading a setting from a query, which an effect case may call only as `SETTING_FUNCTION` is called.
pub const SETTING_READER: &str = "current_setting";
/// Each setting function and what may follow its setting's literal in the statement's text: `set_config`'s value after a comma, `current_setting`'s closing parenthesis or `missing_ok` after a comma.
pub const SETTING_CALLS: &[(&str, &[char])] =
    &[(SETTING_FUNCTION, &[',']), (SETTING_READER, &[',', ')'])];
/// The settings an effect case may change with `set_config`: the time zone, which only its own session reads.
pub const SETTING_FUNCTION_SETTINGS: &[&str] = &["timezone"];
/// The language of the functions an effect case may create: SQL, whose body this check reads; any other runs code it cannot.
pub const ROUTINE_LANGUAGE: &str = "sql";
/// The options a function an effect case creates may set: its language, body, NULL-input behaviour and volatility; never a setting, a security context or another language's parts.
pub const ROUTINE_OPTIONS: &[&str] = &[
    "LANGUAGE",
    "AS",
    "STRICT",
    "CALLED ON NULL INPUT",
    "IMMUTABLE",
    "STABLE",
    "VOLATILE",
];
/// The object kinds that name a function an effect case created: `FUNCTION`, and `ROUTINE`, which names a function or a procedure.
pub const ROUTINE_KINDS: &[&str] = &["FUNCTION", "ROUTINE"];
/// The clauses `ALTER FUNCTION` may set without an action word: the NULL-input behaviour, `RETURNS NULL ON NULL INPUT` written as `STRICT`.
pub const ROUTINE_ALTERATIONS: &[&str] = &["STRICT", "CALLED ON NULL INPUT"];
/// The parser's node of a `DROP` of a named object.
pub const DROP_NODE: &str = "drop_object";
/// The parser's node of an `ALTER` of a named object other than a table.
pub const ALTER_NODE: &str = "alter_object";
/// The parser's node of a `RETURN` statement in a `BEGIN ATOMIC` body.
pub const RETURN_NODE: &str = "return_stmt";
/// The action that renames a function.
pub const ROUTINE_RENAME_ACTION: &str = "RENAME";
/// The action that moves a function to another schema, which must be one the case creates.
pub const ROUTINE_SCHEMA_ACTION: &str = "SET SCHEMA";
/// The actions `ALTER FUNCTION` may take on a function the case created: a new name, or a schema the case creates.
pub const ROUTINE_ACTIONS: &[&str] = &[ROUTINE_RENAME_ACTION, ROUTINE_SCHEMA_ACTION];
/// The sequence functions, whose first argument names a sequence in a string, which must be a literal naming one the case may create: `nextval`, `currval`, and `setval`, which moves only that sequence.
pub const SEQUENCE_FUNCTIONS: &[&str] = &["nextval", "currval", "setval"];
/// Schemas every database has, which an effect case never counts as its own: `public` and the information schema; `pg_` schemas start [`CATALOGUE_TABLE_START`].
pub const BUILT_IN_SCHEMAS: &[&str] = &["public", "information_schema"];
/// How the catalogue's own tables start, which an unqualified name reaches through `pg_catalog`.
pub const CATALOGUE_TABLE_START: &str = "pg_";
/// The parser's node of a utility statement, whose `kind` names it.
pub const UTILITY_NODE: &str = "utility_statement";
/// The parser's nodes of a function call: a plain call, and one with an aggregate's DISTINCT, ORDER BY or FILTER.
pub const CALL_NODES: &[&str] = &["function", "aggregate_function"];
/// The object kind of a schema, which an effect case may create and then qualify names with.
pub const SCHEMA_KIND: &str = "SCHEMA";
/// The object kind and source of `CREATE TYPE ... AS RANGE`, which also creates the range type's constructor functions under its name.
pub const RANGE_TYPE: (&str, &str) = ("TYPE", "AS RANGE");
/// The `data_type` of a type named rather than built in, whose name is written whole, `schema.name` when qualified.
pub const CUSTOM_TYPE: &str = "custom";

/// The alias a table-rows probe gives its table, so it orders by the whole row; no case names a column so.
pub const PROBE_ROW_ALIAS: &str = "sqlbabel_probe_row";
/// The case's schemas, tables and views, as DuckDB's probe lists them: kind, schema and name, schemas with an empty name.
pub const TABLES_PROBE_SQL: &str = "SELECT 'schema'::text AS kind, nspname::text AS schema_name, ''::text AS name \
     FROM pg_namespace WHERE nspname !~ '^pg_' AND nspname <> 'information_schema' \
     UNION ALL SELECT CASE c.relkind WHEN 'v' THEN 'view' ELSE 'table' END, n.nspname::text, c.relname::text \
     FROM pg_class AS c JOIN pg_namespace AS n ON n.oid = c.relnamespace \
     WHERE c.relkind IN ('r', 'v') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
     ORDER BY 1, 2, 3";
/// The time zone, as DuckDB's probe reads it.
pub const SESSION_PROBE_SQL: &str =
    "SELECT 'timezone'::text AS name, current_setting('TimeZone') AS value";
/// The one setting a session probe reads.
pub const TIME_ZONE_SETTING: &str = "timezone";
/// The setting naming the schemas unqualified names resolve in: an effect case may SET it only to schemas it creates and `public`, so no name resolves to `pg_catalog` first, to `pg_temp`, or to the login user's own schema.
pub const SEARCH_PATH_SETTING: &str = "search_path";
/// The schema every database holds, which an effect case may name in its path.
pub const PUBLIC_SCHEMA: &str = "public";
/// The utility statement that resets parts of the session.
pub const DISCARD_UTILITY: &str = "DISCARD";
/// What `DISCARD ALL` resets: every setting and the session authorization too, so the recorder's own session settings with them; an effect case may run it only as its last statement.
pub const DISCARD_ALL: &str = "ALL";
/// The verb the parser writes for `RESET ALL`, which resets every setting, the recorder's own session settings with them; an effect case may run it only as its last statement.
pub const RESET_ALL_VERB: &str = "RESET ALL";
/// The verbs the parser writes for `SET TRANSACTION` and `SET SESSION CHARACTERISTICS AS TRANSACTION`, which set only the case's own session's transaction modes.
pub const TRANSACTION_MODE_VERBS: &[&str] = &["SET TRANSACTION", "SET SESSION CHARACTERISTICS"];
/// The transaction modes those may set: the isolation level, READ ONLY and DEFERRABLE. The recorder cleans up from its own session, and its probes only read, which no mode stops.
pub const TRANSACTION_MODE_SETTINGS: &[&str] = &[
    "transaction_isolation",
    "transaction_read_only",
    "transaction_deferrable",
];
