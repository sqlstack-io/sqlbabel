//! `with_zone_rules`: convert with or without reading region names by DuckDB's zone rules.

use crate::databricks::zones::_helpers::rules::replaced;

/// Runs `convert` with region names read by DuckDB's zone rules when `allowed`, relying on the divergence `zone_rules`; otherwise a zone function converts only zones always at offset zero and raises for any other zone, as when the policy refuses that divergence.
pub fn with_zone_rules<T>(allowed: bool, convert: impl FnOnce() -> T) -> T {
    let _restore = replaced(allowed);
    convert()
}
