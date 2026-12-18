//! What a DuckDB effect case may run: the statements it may start with, the objects it may create, alter or drop, and the words that reach outside it.

/// A single positional read of the content-addressed CSV copied into replay's private file.
pub(crate) const STAGED_CSV_COPY: &str = r"\A(?i-u:COPY\s+[a-z_][a-z0-9_]*\s+FROM\s+)'/Volumes/(?:[a-zA-Z0-9_-]+/){3}[0-9a-f]{64}\.csv'(?i-u:\s+(?:\(FORMAT\s+CSV,\s*HEADER\s+TRUE\)|WITH\s+DELIMITER\s+','\s+CSV\s+HEADER))\z";
/// The keywords an effect statement may start with; any other statement is refused.
pub const EFFECT_STATEMENTS: [&str; 8] = [
    "CREATE", "INSERT", "UPDATE", "DELETE", "ALTER", "DROP", "TRUNCATE", "MERGE",
];
/// The transaction and prepared-statement statements an effect case may run, each within the in-memory database.
pub const SESSION_STATEMENTS: [&str; 9] = [
    "BEGIN",
    "START",
    "COMMIT",
    "END",
    "ROLLBACK",
    "ABORT",
    "PREPARE",
    "EXECUTE",
    "DEALLOCATE",
];
/// The statements an effect case may run only on a variable, as `SET VARIABLE` and `RESET VARIABLE`; on a setting they reach outside the case.
pub const VARIABLE_STATEMENTS: [&str; 2] = ["SET", "RESET"];
/// The word that makes a `SET` or `RESET` act on a variable.
pub const VARIABLE_WORD: &str = "VARIABLE";
/// The sole attachment source that does not name a file or remote database.
pub const MEMORY_DATABASE: &str = ":memory:";
/// The statements that name the kind of object they act on, which must be one of `OBJECT_KINDS`.
pub const OBJECT_STATEMENTS: [&str; 3] = ["CREATE", "ALTER", "DROP"];
/// The words that may stand between such a statement's keyword and the kind of object it acts on.
pub const OBJECT_MODIFIERS: [&str; 6] = ["OR", "REPLACE", "TEMP", "TEMPORARY", "UNIQUE", "SECURE"];
/// The kinds of object an effect case may create, alter or drop: those of the in-memory database it runs in.
pub const OBJECT_KINDS: [&str; 8] = [
    "TABLE", "VIEW", "SCHEMA", "SEQUENCE", "INDEX", "TYPE", "MACRO", "TRIGGER",
];
/// Words that reach a file, another database, an extension, a secret, the environment or a setting, refused wherever they appear.
pub const OUTSIDE_WORDS: [&str; 14] = [
    "attach",
    "detach",
    "copy",
    "install",
    "load",
    "export",
    "import",
    "pragma",
    "checkpoint",
    "secret",
    "getenv",
    "glob",
    "sniff_csv",
    "current_setting",
];
/// The start of DuckDB's file readers, such as `read_csv` and `read_parquet`.
pub const READER_PREFIX: &str = "read_";
/// The end of DuckDB's file scans, such as `parquet_scan` and `iceberg_scan`.
pub const SCAN_SUFFIX: &str = "_scan";
/// The words after which a string names a file DuckDB reads as a table.
pub const RELATION_WORDS: [&str; 2] = ["FROM", "JOIN"];
/// Characters a path holds, which a quoted name read as a table would turn into a file read.
pub const PATH_CHARACTERS: [char; 4] = ['.', '/', '\\', ':'];
/// The statement separator, which an effect statement may not hold.
pub const SEPARATOR: char = ';';
