//! `snowflake_evidence`: the Snowflake profile for the registry.

use crate::snowflake::profile::models::SnowflakeEvidence;

/// The Snowflake evidence profile.
pub fn snowflake_evidence() -> &'static SnowflakeEvidence {
    &SnowflakeEvidence
}
