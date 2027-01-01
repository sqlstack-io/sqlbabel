//! Constants of the dialect-free steps.

/// The family a call's argument records when no conversion typed it.
pub const UNTYPED: &str = "untyped";

/// The symbol of a divide that keeps whole numbers.
pub(crate) const WHOLE_DIVIDE: &str = "//";
/// The symbols that raise a number to a power.
pub(crate) const POWER_SYMBOLS: &[&str] = &["**", "^"];
/// The calls that divide as `//` and `%` do.
pub(crate) const DIVIDE_CALLS: &[&str] = &["divide", "mod"];
/// The calls that compute as an arithmetic operator does.
pub(crate) const ARITHMETIC_CALLS: &[&str] = &[
    "add", "subtract", "multiply", "divide", "mod", "pow", "power",
];
/// The nodes of two operands, `left` and `right`, whose result is NULL where either is.
pub(crate) const PAIRED_OPERATIONS: &[&str] = &[
    "add",
    "sub",
    "mul",
    "div",
    "mod",
    "eq",
    "neq",
    "lt",
    "lte",
    "gt",
    "gte",
    "bitwise_and",
    "bitwise_or",
    "bitwise_left_shift",
    "bitwise_right_shift",
    "concat",
];
/// The lambda parameter that reads the operands a list holds in the DuckDB SQL written for PostgreSQL.
pub(crate) const HELD_OPERANDS: &str = "pg_held";
