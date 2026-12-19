//! Tables declared in a project's source YAML files, with the file named in errors and warnings.

use std::path::Path;

use sqlbabel_semantics::snowflake::types::main::duckdb_source_tables::duckdb_source_tables;
use sqlbabel_semantics::snowflake::types::main::source_tables::source_tables;
use sqlbabel_semantics::snowflake::types::models::SourceTables;
use sqlbabel_syntax::tokens::models::Dialect;

/// Each table the file at `path` declares, and warnings naming the file.
pub(crate) fn source_relations(path: &Path, dialect: Dialect) -> Result<SourceTables, String> {
    let failed = |reason: String| format!("{}: {reason}", path.display());
    let text = std::fs::read_to_string(path).map_err(|error| failed(error.to_string()))?;
    let mut found = match dialect {
        Dialect::DuckDB => duckdb_source_tables(&text),
        _ => source_tables(&text),
    }
    .map_err(failed)?;
    found.warnings = found.warnings.into_iter().map(failed).collect();
    Ok(found)
}
