//! `evidence_profile`: the registry of each recording warehouse's evidence profile.

use sqlbabel_policy::policy::models::EvidenceDialect;

#[cfg(feature = "bigquery")]
use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
#[cfg(feature = "clickhouse")]
use crate::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
#[cfg(feature = "databricks")]
use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
#[cfg(any(
    not(feature = "bigquery"),
    not(feature = "clickhouse"),
    not(feature = "databricks"),
    not(feature = "postgres"),
    not(feature = "sqlite")
))]
use crate::dialects::constants::NOT_COMPILED;
#[cfg(any(not(feature = "duckdb"), not(feature = "snowflake")))]
use crate::dialects::constants::SHARED_EVIDENCE;
use crate::dialects::types::EvidenceProfile;
#[cfg(feature = "duckdb")]
use crate::duckdb::profile::main::duckdb_evidence::duckdb_evidence;
#[cfg(feature = "postgres")]
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
#[cfg(feature = "snowflake")]
use crate::snowflake::profile::main::snowflake_evidence::snowflake_evidence;
#[cfg(feature = "sqlite")]
use crate::sqlite::profile::main::sqlite_evidence::sqlite_evidence;

/// The evidence profile of `dialect`, or why this build cannot read its evidence.
pub fn evidence_profile(dialect: EvidenceDialect) -> Result<&'static dyn EvidenceProfile, String> {
    match dialect {
        #[cfg(feature = "bigquery")]
        EvidenceDialect::Bigquery => Ok(bigquery_evidence()),
        #[cfg(not(feature = "bigquery"))]
        EvidenceDialect::Bigquery => Err(format!("{NOT_COMPILED} {}", dialect.name())),
        #[cfg(feature = "clickhouse")]
        EvidenceDialect::ClickHouse => Ok(clickhouse_evidence()),
        #[cfg(not(feature = "clickhouse"))]
        EvidenceDialect::ClickHouse => Err(format!("{NOT_COMPILED} {}", dialect.name())),
        #[cfg(feature = "databricks")]
        EvidenceDialect::Databricks => Ok(databricks_evidence()),
        #[cfg(not(feature = "databricks"))]
        EvidenceDialect::Databricks => Err(format!("{NOT_COMPILED} {}", dialect.name())),
        #[cfg(feature = "postgres")]
        EvidenceDialect::Postgres => Ok(postgres_evidence()),
        #[cfg(not(feature = "postgres"))]
        EvidenceDialect::Postgres => Err(format!("{NOT_COMPILED} {}", dialect.name())),
        #[cfg(feature = "sqlite")]
        EvidenceDialect::Sqlite => Ok(sqlite_evidence()),
        #[cfg(not(feature = "sqlite"))]
        EvidenceDialect::Sqlite => Err(format!("{NOT_COMPILED} {}", dialect.name())),
        #[cfg(feature = "duckdb")]
        EvidenceDialect::Duckdb => Ok(duckdb_evidence()),
        #[cfg(not(feature = "duckdb"))]
        EvidenceDialect::Duckdb => Ok(&SHARED_EVIDENCE),
        #[cfg(feature = "snowflake")]
        EvidenceDialect::Snowflake => Ok(snowflake_evidence()),
        #[cfg(not(feature = "snowflake"))]
        EvidenceDialect::Snowflake => Ok(&SHARED_EVIDENCE),
    }
}
