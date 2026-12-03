//! How the Databricks recording tool writes its journals.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// The client every Databricks journal was recorded through.
pub const DATABRICKS_CONNECTOR: &str = "Databricks SQL Statement Execution API 2.0";
/// What names the importer in the results it writes.
pub const IMPORTER: &str = "sqlbabel import-databricks";
/// The journal state of a statement that returned rows.
pub const SUCCEEDED: &str = "SUCCEEDED";
/// The journal state of a statement that raised an error.
pub const FAILED: &str = "FAILED";
/// What precedes the SQLSTATE in a Databricks error message.
pub const SQLSTATE_MARKER: &str = "SQLSTATE: ";
/// The length of a SQLSTATE.
pub const SQLSTATE_LENGTH: usize = 5;
/// The length of a SQLSTATE's class.
pub const SQLSTATE_CLASS_LENGTH: usize = 2;
/// What starts the key the recording tool gives a pending case, before its reference.
pub const PENDING_KEY_START: &str = "p:";
/// Databricks error classes whose SQLSTATE class is otherwise no case outcome but which the case itself raises: RAISE_ERROR and ASSERT_TRUE, an array longer than an array holds, and a map built with a repeated key.
pub const RECORDABLE_ERROR_CLASSES: &[&str] = &[
    "USER_RAISED_EXCEPTION",
    "COLLECTION_SIZE_LIMIT_EXCEEDED",
    "DUPLICATED_MAP_KEY",
];
/// Databricks error messages that name no error class or SQLSTATE but that the case's own SQL raises, each the whole message, with the kind of error it is.
pub const RECORDABLE_UNCLASSED_MESSAGES: &[(&str, ErrorKind)] = &[
    (
        "The key array and value array of MapData must have the same length.",
        ErrorKind::InvalidArgument,
    ),
    ("integer overflow", ErrorKind::NumericOverflow),
];
/// How Databricks error messages open that name no error class or SQLSTATE but that the case's own SQL raises, each followed by the SQL's own text or position.
pub const RECORDABLE_UNCLASSED_OPENINGS: &[&str] = &[
    "Invalid XPath '",
    "The duration and time inputs to window must be an integer, long or string literal.; line ",
    "Unrecognized token '",
    "Invalid UTF-8 start byte ",
];
/// What opens a Databricks error class at the start of its message.
pub const ERROR_CLASS_OPEN: char = '[';
/// What starts the name of every schema the recorder runs an effect case in; a returned cell holding it after import names an object of another run or case.
pub const RUN_SCHEMA_PREFIX: &str = "sqb_e2_";
/// What a schema or catalog a case creates is named, before its number: `s<n>` or `c<n>`.
pub const CREATED_NAME_KINDS: &[char] = &['s', 'c'];
/// Text a returned cell never holds in evidence: an address, such as an owner's, or a path to storage.
pub const UNRECORDED_CELL_TEXT: &[&str] = &["@", "://"];
