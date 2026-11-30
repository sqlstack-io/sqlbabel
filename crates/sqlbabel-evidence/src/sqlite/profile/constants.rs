//! How SQLite results keep each cell's storage class, and how SQLite names its errors.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// What separates a stored cell's storage class from its value, as in `integer:42`.
pub const CLASS_SEPARATOR: char = ':';
/// The storage classes a non-NULL cell may have, as stored cells and result types name them.
pub const INTEGER_CLASS: &str = "integer";
pub const REAL_CLASS: &str = "real";
pub const TEXT_CLASS: &str = "text";
pub const BLOB_CLASS: &str = "blob";
/// Each storage class with the result type a column whose non-NULL cells all have it is recorded as.
pub const CLASS_TYPES: [(&str, &str); 4] = [
    (INTEGER_CLASS, "INTEGER"),
    (REAL_CLASS, "REAL"),
    (TEXT_CLASS, "TEXT"),
    (BLOB_CLASS, "BLOB"),
];
/// The result type of a column whose every cell is NULL, which has no storage class.
pub const NULL_TYPE: &str = "NULL";
/// The result type of a column whose cells have more than one storage class; no DuckDB type holds them.
pub const MIXED_TYPE: &str = "MIXED";
/// SQLite's `SQLITE_ERROR` and `SQLITE_TOOBIG`, the result codes of errors a statement raises as it runs.
pub const SQLITE_ERROR: i64 = 1;
pub const SQLITE_TOOBIG: i64 = 18;
/// The kinds of SQLite errors by their whole message, under `SQLITE_ERROR`.
pub const MESSAGE_KINDS: &[(&str, ErrorKind)] = &[
    ("integer overflow", ErrorKind::NumericOverflow),
    (
        "input to median() is not numeric",
        ErrorKind::InvalidArgument,
    ),
    (
        "input to percentile() is not numeric",
        ErrorKind::InvalidArgument,
    ),
    (
        "input to percentile_cont() is not numeric",
        ErrorKind::InvalidArgument,
    ),
    (
        "input to percentile_disc() is not numeric",
        ErrorKind::InvalidArgument,
    ),
    (
        "json_object() labels must be TEXT",
        ErrorKind::InvalidArgument,
    ),
];
/// The starts of `SQLITE_ERROR` messages that name the argument after them, and the kind each is: `json_array_insert` at a member of an object names its path.
pub const MESSAGE_START_KINDS: &[(&str, ErrorKind)] =
    &[("not an array element: ", ErrorKind::InvalidArgument)];
/// The kind of `SQLITE_TOOBIG`: a string or blob beyond the build's length limit.
pub const TOOBIG_KIND: ErrorKind = ErrorKind::InvalidArgument;
/// The extended result codes of the constraints a constraint violation names, SQLite's `SQLITE_CONSTRAINT_PRIMARYKEY`, `_UNIQUE`, `_NOTNULL` and `_CHECK`; another constraint's code, such as a foreign key's, has no kind.
pub const CONSTRAINT_CODES: [i64; 4] = [1555, 2067, 1299, 275];
/// SQLite's bare `SQLITE_CONSTRAINT`, which `ALTER TABLE ... ADD CHECK` raises with `CONSTRAINT_FAILED` where a row breaks the condition.
pub const SQLITE_CONSTRAINT: i64 = 19;
pub const CONSTRAINT_FAILED: &str = "constraint failed";
/// The SQLite query reading the case's tables and views in both schemas, as kind, schema and name; SQLite's own `sqlite_` tables are not the case's.
pub const TABLES_PROBE_SQL: &str = "SELECT type AS kind, 'main' AS schema_name, name FROM main.sqlite_schema \
     WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite!_%' ESCAPE '!' \
     UNION ALL SELECT type, 'temp', name FROM temp.sqlite_schema \
     WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite!_%' ESCAPE '!' ORDER BY 1, 2, 3";
/// The keywords an effect case's setup and statements may start with: tables, indexes and views, rows, and transactions.
pub const EFFECT_STATEMENTS: &[&str] = &[
    "CREATE",
    "DROP",
    "ALTER",
    "INSERT",
    "REPLACE",
    "UPDATE",
    "DELETE",
    "WITH",
    "SELECT",
    "VALUES",
    "BEGIN",
    "COMMIT",
    "END",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
    "PRAGMA",
];
/// Words no effect case may hold anywhere, read as keywords or as names: those that reach a file or another database, or define a trigger, whose body the check does not read.
pub const OUTSIDE_WORDS: &[&str] = &[
    "attach",
    "detach",
    "vacuum",
    "trigger",
    "load_extension",
    "writable_schema",
];
/// The keyword of a statement that creates an object.
pub const CREATE_KEYWORD: &str = "CREATE";
/// The word that, within the first words of a CREATE, makes it a virtual table, whose module may reach outside the case.
pub const VIRTUAL_WORD: &str = "VIRTUAL";
/// How many words after CREATE may come before VIRTUAL: `TEMP` or `TEMPORARY`.
pub const CREATE_PREFIX_WORDS: usize = 2;
/// The keyword of a pragma statement.
pub const PRAGMA_KEYWORD: &str = "PRAGMA";
/// The one pragma an effect case may read or set: foreign-key enforcement, which conversion refuses to change.
pub const EFFECT_PRAGMA: &str = "foreign_keys";
/// How SQLite's own tables and settings start, which no effect case may name.
pub const SQLITE_NAME_START: &str = "sqlite_";
