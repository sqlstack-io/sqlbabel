//! The Python replay's runtime and files.

/// The Python replay's driver, which registers the request's functions through the package's runtime.
pub const PYTHON_REPLAY_SOURCE: &str = include_str!("python/sqlbabel_replay.py");
/// The driver's file in a Python replay's directory.
pub const PYTHON_REPLAY_SCRIPT: &str = "sqlbabel_replay.py";
/// The sqlbabel package's Python runtime, the published package's own files by their path in a replay's directory, beside a package marker that loads nothing else.
pub const PYTHON_RUNTIME_FILES: &[(&str, &str)] = &[
    (
        "sqlbabel/__init__.py",
        "\"\"\"The sqlbabel package's Python runtime, for a replay.\"\"\"\n",
    ),
    (
        "sqlbabel/python_runtime/__init__.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/__init__.py"),
    ),
    (
        "sqlbabel/python_runtime/constants.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/constants.py"),
    ),
    (
        "sqlbabel/python_runtime/exceptions.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/exceptions.py"),
    ),
    (
        "sqlbabel/python_runtime/types.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/types.py"),
    ),
    (
        "sqlbabel/python_runtime/_helpers/__init__.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/_helpers/__init__.py"),
    ),
    (
        "sqlbabel/python_runtime/_helpers/crossing.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/_helpers/crossing.py"),
    ),
    (
        "sqlbabel/python_runtime/main/__init__.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/main/__init__.py"),
    ),
    (
        "sqlbabel/python_runtime/main/register_functions.py",
        include_str!("../../../../python/src/sqlbabel/python_runtime/main/register_functions.py"),
    ),
];
/// The request a Python replay reads.
pub const PYTHON_REPLAY_REQUEST: &str = "request.json";
/// The database a Python replay stores its rows in.
pub const PYTHON_REPLAY_DATABASE: &str = "result.duckdb";
/// The file a Python replay writes DuckDB's error to.
pub const PYTHON_REPLAY_ERROR: &str = "error.txt";
/// The table holding a Python replay's rows, in order.
pub const PYTHON_REPLAY_RESULT: &str = "result";
/// The parse every override body's `SELECT (<body>)` must match but for its select item.
pub const EXPRESSION_TEMPLATE: &str = "SELECT (NULL)";
/// The serialised select node's list of select items.
pub const SELECT_ITEMS: &str = "select_list";
/// The one column DuckDB answers a statement that changes rows with, holding how many.
pub const COUNT_COLUMN: &str = "Count";
/// The one column DuckDB answers a statement with when it changes no rows and reports no count.
pub const SUCCESS_COLUMN: &str = "Success";
