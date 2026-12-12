//! `known_difference`: one known difference of the PostgreSQL policy by its divergence name.

use crate::known_differences::models::KnownDifference;
use crate::postgres::constants::KNOWN_DIFFERENCES;

/// The entry describing the PostgreSQL divergence `name`, such as `postgres_session_zone_utc`, if there is one.
pub fn known_difference(name: &str) -> Option<&'static KnownDifference> {
    KNOWN_DIFFERENCES.iter().find(|entry| entry.name == name)
}
