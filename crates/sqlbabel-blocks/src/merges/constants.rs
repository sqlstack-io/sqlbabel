//! Names and refusal reasons of the MERGE building blocks.

/// The MERGE guard against a target row matched more than once: `duckdb.merge_match_guard`.
pub const MERGE_MATCH_GUARD: &str = "duckdb.merge_match_guard";
/// Why a MERGE into a table with a column named `rowid` is refused: the guard tells target rows apart by DuckDB's `rowid`, which the column hides.
pub const MERGE_GUARD_ROWID_COLUMN: &str = "no rule checks a MERGE target with a column named rowid for rows matched more than once, as the column hides the row identity DuckDB's check reads";
/// The MERGE clause condition that leaves one match of each target row to act: `duckdb.merge_first_match`.
pub const MERGE_FIRST_MATCH: &str = "duckdb.merge_first_match";
/// Why a lone DELETE MERGE between relations with a column named `rowid` is refused: the condition keeping one match per target row reads DuckDB's `rowid`, which the column hides.
pub const MERGE_FIRST_MATCH_ROWID_COLUMN: &str = "no rule deletes a target row once per MERGE when the target or the source has a column named rowid, as the column hides the row identity DuckDB's count reads";
