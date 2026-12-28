//! A local setup and the query that reads it, resolved without executing the setup.

use crate::duckdb::analysis::_helpers::catalogue::{LOCAL, catalogue_query};
use crate::duckdb::analysis::_helpers::in_memory::snapshot_query;

/// Supported projections on relations in the active database and schema.
#[derive(Clone, Copy, Debug)]
pub enum RelationRead {
    Objects,
    Views,
    ViewFlags,
    Tables,
    TableKind,
    Columns,
}

impl RelationRead {
    /// Both the source converter and the writer binder use this executable DuckDB spelling.
    pub fn duckdb(self, table: &str, view: &str) -> String {
        let name = table.replace('\'', "''");
        let relation = table.replace('"', "\"\"");
        let view = view.replace('\'', "''");
        match self {
            Self::Objects => format!(
                "SELECT table_name AS \"name\", CASE table_type WHEN 'BASE TABLE' THEN 'TABLE' ELSE table_type END AS \"kind\" FROM information_schema.tables WHERE table_catalog = current_database() AND table_schema = current_schema() AND table_name IN ('{name}', '{view}') ORDER BY \"name\""
            ),
            Self::Views | Self::ViewFlags => {
                let flags = if matches!(self, Self::ViewFlags) {
                    ", 'false' AS is_secure, 'false' AS is_materialized"
                } else {
                    ""
                };
                format!(
                    "SELECT view_name AS \"name\"{flags} FROM duckdb_views() WHERE {LOCAL} AND view_name = '{view}'"
                )
            }
            Self::Tables | Self::TableKind => {
                let kind = if matches!(self, Self::TableKind) {
                    ", 'TABLE' AS kind"
                } else {
                    ""
                };
                format!(
                    "SELECT table_name AS \"name\"{kind}, (SELECT count(*) FROM \"{relation}\")::DECIMAL(38,0) AS \"rows\" FROM duckdb_tables() WHERE {LOCAL} AND table_name = '{name}'"
                )
            }
            Self::Columns => format!(
                "SELECT table_name, column_name, coalesce(comment, '') AS \"comment\" FROM duckdb_columns() WHERE {LOCAL} AND table_name = '{name}' ORDER BY column_name"
            ),
        }
    }
}

/// A closed input resolved to one query, with its catalogue step when it is not a snapshot.
#[derive(Debug)]
pub struct ClosedQuery {
    /// The read-only DuckDB query the writer converts.
    pub sql: String,
    /// The registered family whose setup and read matched together.
    pub step: Option<&'static str>,
}

impl ClosedQuery {
    /// Resolve a snapshot before trying a catalogue in the same local database.
    pub fn bind(setup: &str, read: &str) -> Option<Self> {
        if setup.starts_with("ATTACH ")
            && let Some(sql) = snapshot_query(setup, read)
        {
            return Some(Self { sql, step: None });
        }
        let (id, sql) = catalogue_query(setup, read)?;
        Some(Self {
            sql,
            step: Some(id),
        })
    }
}
