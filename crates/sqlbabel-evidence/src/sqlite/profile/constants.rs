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
];
/// The kind of `SQLITE_TOOBIG`: a string or blob beyond the build's length limit.
pub const TOOBIG_KIND: ErrorKind = ErrorKind::InvalidArgument;
