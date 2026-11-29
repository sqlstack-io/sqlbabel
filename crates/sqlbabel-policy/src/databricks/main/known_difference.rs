//! `known_difference`: one known difference of the Databricks policy by its divergence name.

use crate::databricks::constants::KNOWN_DIFFERENCES;
use crate::known_differences::models::KnownDifference;

/// The entry describing the Databricks divergence `name`, such as `sin_last_place`, if there is one.
pub fn known_difference(name: &str) -> Option<&'static KnownDifference> {
    KNOWN_DIFFERENCES.iter().find(|entry| entry.name == name)
}
