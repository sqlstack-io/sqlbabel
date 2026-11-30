//! Replay settings, and the Python functions a replay registers.

use std::path::PathBuf;

use serde::Serialize;
use sqlbabel_compare::values::models::ResultSet;

/// The DuckDB session a case replays in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaySettings {
    /// DuckDB's `TimeZone`.
    pub time_zone: String,
    /// DuckDB's `default_null_order`.
    pub null_order: String,
}

/// A clock case's replay: its rows and DuckDB's clock read just before and after the query.
#[derive(Clone, Debug)]
pub struct ClockedReplay {
    /// The query's rows.
    pub rows: ResultSet,
    /// Microseconds since 1970-01-01 00:00:00 UTC just before the query.
    pub before_micros: i64,
    /// Microseconds since 1970-01-01 00:00:00 UTC just after the query.
    pub after_micros: i64,
}

/// A Python function a replay registers in DuckDB before its statement runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PythonFunction {
    /// The name the converted SQL calls.
    pub name: String,
    /// How values cross: `scalar-v1` or `variant-json-v1`.
    pub abi: String,
    /// The DuckDB parameter types, in order.
    pub arguments: Vec<String>,
    /// The DuckDB type of the result.
    pub returns: String,
    /// `volatile` or `immutable`.
    pub volatility: String,
    /// `called` or `returns_null`.
    pub null_input: String,
    /// The handler the source defines.
    pub handler: String,
    /// The Python source.
    pub source: String,
}

/// The Python functions a replay needs, and the interpreter that registers them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonReplay {
    /// A Python interpreter with the duckdb package SQLBabel links.
    pub interpreter: PathBuf,
    /// The functions.
    pub functions: Vec<PythonFunction>,
}

/// What one effect statement did on DuckDB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayedStatement {
    /// It completed and reported this many affected rows.
    Counted(u64),
    /// It completed and reported no count.
    Uncounted,
    /// It completed and returned rows, which only an effect case recording them compares.
    Rows,
    /// It raised this error.
    Raised(String),
}

/// An effect case's replay: each statement's outcome and each probe's rows before and after the statements.
#[derive(Clone, Debug)]
pub struct EffectReplay {
    /// Each statement's outcome, in order.
    pub outcomes: Vec<ReplayedStatement>,
    /// Each probe's rows after the setup.
    pub before: Vec<sqlbabel_compare::values::models::ResultSet>,
    /// Each probe's rows after the statements.
    pub after: Vec<sqlbabel_compare::values::models::ResultSet>,
    /// The rows each statement returned, where it returned rows, in statement order.
    pub returned: Vec<Option<sqlbabel_compare::values::models::ResultSet>>,
}
