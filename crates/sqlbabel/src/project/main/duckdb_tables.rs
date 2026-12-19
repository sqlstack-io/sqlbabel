//! DuckDB physical tables from project sources, without loading functions or overrides.

use crate::project::_helpers::declarations::{no_clash, source_tables};
use serde_json::{Map, Value};
use sqlbabel_policy::config::models::ProjectConfig;
use sqlbabel_syntax::tokens::models::Dialect;
use std::path::Path;

/// Reject duplicate names before exposing the declarations to the converter.
pub(crate) fn duckdb_tables(
    root: &Path,
    project: &ProjectConfig,
) -> Result<(Map<String, Value>, Vec<String>), String> {
    let ((tables, declarations), warnings) = source_tables(root, project, Dialect::DuckDB)?;
    no_clash(&declarations)?;
    Ok((tables, warnings))
}
