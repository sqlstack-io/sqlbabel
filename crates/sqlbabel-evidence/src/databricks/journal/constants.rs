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
/// What a Databricks error message or returned cell holds that evidence never records, each a pattern and what a message is stored with in its place, applied in order: URLs and storage paths, addresses, request ids, the account, the metastore, principals, buckets, workspace hosts, cluster ids, pipeline, update and statement ids, and warehouse ids.
pub const MESSAGE_MASKS: &[(&str, &str)] = &[
    (r"\b[a-z][a-z0-9+.-]*:/[^\s'`]*", "<url>"),
    (r#"[^\s'`"<>()\[\],;]+@[^\s'`"<>()\[\],;]+"#, "<address>"),
    (r"RequestId=[0-9a-f-]+", "RequestId=<id>"),
    (
        r"\baccount [0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\b",
        "account <account>",
    ),
    (r"\bMetastore '[^']*'", "Metastore '<metastore>'"),
    (
        r"`[^`]*` of type METASTORE\b",
        "`<metastore>` of type METASTORE",
    ),
    (r"\bPrincipal '[^']*'", "Principal '<principal>'"),
    (r"\bstorage bucket '[^']*'", "storage bucket '<bucket>'"),
    (
        r"\b[a-z0-9-]+\.(?:cloud\.databricks\.com|azuredatabricks\.net|gcp\.databricks\.com)\b",
        "<host>",
    ),
    (r"\b\d{4}-\d{6}-[a-z0-9]{8}\b", "<cluster>"),
    (
        r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
        "<id>",
    ),
    (
        r"\b([Ww]arehouse(?: id)?) [`']?[0-9a-f]{16}\b[`']?",
        "$1 <id>",
    ),
];
/// The columns of returned rows that name a person, a service or the compute that ran a statement, never recorded.
pub const UNRECORDED_COLUMNS: &[&str] = &[
    "owner",
    "creator",
    "created_by",
    "updated_by",
    "last_modified_by",
    "pipeline_id",
    "cluster_id",
    "warehouse_id",
];
