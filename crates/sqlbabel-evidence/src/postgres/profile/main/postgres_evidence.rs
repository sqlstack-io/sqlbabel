//! `postgres_evidence`: the PostgreSQL evidence profile, for the registry and the importer.

use crate::postgres::profile::models::PostgresEvidence;

/// The PostgreSQL evidence profile.
pub fn postgres_evidence() -> &'static PostgresEvidence {
    &PostgresEvidence
}
