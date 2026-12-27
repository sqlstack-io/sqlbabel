//! Type aliases of the named steps.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// The `(precision, scale)` of each NUMBER operand of a step, in order, then of its result.
pub type TypeTuple = Vec<(u8, u8)>;

/// A step's DuckDB lowering over its operands' SQL and types, or why those types are outside the step.
pub type StepBlock = fn(&[String], &[SnowflakeType], &ProvenanceLog) -> Result<String, String>;

/// Each hole in a DuckDB expression template holds its matching subtree, if used.
pub type Bound<'a> = [Option<&'a serde_json::Value>; crate::steps::constants::STEP_HOLES.len()];

/// A polygon step's representation, coverage and TRY flags, its policy switch and parsed formula.
pub(crate) type PolygonForm = ((bool, bool, bool), bool, serde_json::Value);
