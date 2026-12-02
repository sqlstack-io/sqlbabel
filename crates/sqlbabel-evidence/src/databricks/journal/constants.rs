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
/// Databricks error messages that name no error class or SQLSTATE but that the case's own SQL raises, each the whole message, with the kind of error it is; the JVM refuses an array longer than its maximum length on any machine, so a length argument near INT's maximum raises it.
pub const RECORDABLE_UNCLASSED_MESSAGES: &[(&str, ErrorKind)] = &[
    (
        "The key array and value array of MapData must have the same length.",
        ErrorKind::InvalidArgument,
    ),
    ("integer overflow", ErrorKind::NumericOverflow),
    ("Tolerance must be non-negative", ErrorKind::InvalidArgument),
    (
        "Requested array size exceeds VM limit",
        ErrorKind::InvalidArgument,
    ),
    (
        "Can not create a Path from an empty string",
        ErrorKind::InvalidArgument,
    ),
];
/// How Databricks error messages open that name no error class or SQLSTATE but that the case's own SQL raises, each followed by the SQL's own text or position.
pub const RECORDABLE_UNCLASSED_OPENINGS: &[&str] = &[
    "Invalid XPath '",
    "The duration and time inputs to window must be an integer, long or string literal.; line ",
    "Unrecognized token '",
    "Invalid UTF-8 start byte ",
];
/// Databricks error messages that answer the recording's environment rather than the case's SQL, each by its error class, or by how its message opens when it names none, with why. An empty opening matches only an empty message.
pub const ENVIRONMENT_ERRORS: &[(&str, &str)] = &[
    (
        "[FEATURE_NOT_ENABLED]",
        "the warehouse has not enabled a feature the case uses",
    ),
    (
        "[INTERNAL_ERROR]",
        "the engine reports a fault of its own, a bug in Spark or a plugin",
    ),
    (
        "Unauthorized path for a file reference.",
        "the recording account may not read the path",
    ),
    (
        "class org.apache.spark.unsafe.types.UTF8String cannot be cast to class ",
        "the engine fails on an internal cast of its own values instead of rejecting the argument",
    ),
    ("", "the engine reports an error without a message"),
];
/// What opens a Databricks error class at the start of its message.
pub const ERROR_CLASS_OPEN: char = '[';
