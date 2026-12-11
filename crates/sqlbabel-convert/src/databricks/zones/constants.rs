//! The errors a zone check raises, and the divergence a region name's value relies on.

/// The error a zone name raises when no rule shows Databricks reads it as a zone at offset zero or as a region name ICU reads as Java does.
pub const UNREAD_ZONE_ERROR: &str = "no rule reads this zone name as Databricks reads a zone";
/// The error a region name raises at an instant before 1970, where tz database releases differ for regions that later became links.
pub const ZONE_HISTORY_ERROR: &str =
    "no rule reads this region name before 1970 as Databricks reads it";
/// The divergence a region name's value relies on: DuckDB reads the region's rules from its ICU's tz database release, Databricks from its JVM's, and the two can differ where a region's rules changed between them.
pub const ZONE_RULES_DIVERGENCE: &str = "zone_rules";
/// The lookup a zone check admits a region name by; the zone function emitting it relies on ZONE_RULES_DIVERGENCE.
pub const REGION_LOOKUP: &str = "SELECT name FROM pg_timezone_names()";
