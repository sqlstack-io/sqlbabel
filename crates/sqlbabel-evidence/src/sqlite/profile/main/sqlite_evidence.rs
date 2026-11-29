//! `sqlite_evidence`: the SQLite evidence profile, for the registry and the importer.

use crate::sqlite::profile::models::SqliteEvidence;

/// The SQLite evidence profile.
pub fn sqlite_evidence() -> &'static SqliteEvidence {
    &SqliteEvidence
}
