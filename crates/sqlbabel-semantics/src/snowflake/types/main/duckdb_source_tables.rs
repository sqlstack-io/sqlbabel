//! Project source declarations without Snowflake identifier folding or type coercion.

use crate::snowflake::types::_helpers::source_file::source_relations;
use crate::snowflake::types::models::SourceTables;
use sqlbabel_syntax::tokens::models::Dialect;

/// Keep DuckDB types as written until conversion binds the referenced relation.
pub fn duckdb_source_tables(text: &str) -> Result<SourceTables, String> {
    source_relations(text, Dialect::DuckDB)
}
