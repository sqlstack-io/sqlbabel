//! `zone_rules_allowed`: whether a zone function converted now may read a region name.

use crate::databricks::zones::_helpers::rules::allowed;

/// Whether a zone function converted now may read a region name by DuckDB's zone rules: true outside [`with_zone_rules`](crate::databricks::zones::main::with_zone_rules::with_zone_rules) with `false`.
pub(in crate::databricks) fn zone_rules_allowed() -> bool {
    allowed()
}
