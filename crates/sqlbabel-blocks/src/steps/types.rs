//! Type aliases of the named steps.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// The `(precision, scale)` of each NUMBER operand of a step, in order, then of its result.
pub type TypeTuple = Vec<(u8, u8)>;

/// A step's DuckDB lowering over its operands' SQL and types, or why those types are outside the step.
pub type StepBlock = fn(&[String], &[SnowflakeType], &ProvenanceLog) -> Result<String, String>;
