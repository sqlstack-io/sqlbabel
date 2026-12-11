//! `clickhouse_evidence`: the ClickHouse evidence profile, for the registry and the importer.

use crate::clickhouse::profile::models::ClickHouseEvidence;

/// The ClickHouse evidence profile.
pub fn clickhouse_evidence() -> &'static ClickHouseEvidence {
    &ClickHouseEvidence
}
