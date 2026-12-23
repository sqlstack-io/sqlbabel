//! Spatial index encodings.

/// Base-32 alphabet in geohash bit order.
pub const GEOHASH_DIGITS: &str = "0123456789bcdefghjkmnpqrstuvwxyz";

/// Four bits encode the resolution.
pub const LEVEL: &str = "((c >> 52) & 15)";
/// Twelve base cells have a missing child direction.
pub const PENTAGON_BASE: &str = "((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117)";

/// DuckDB's native compaction of the checked cell list `xs`.
pub const H3_COMPACT_CELLS: &str = "h3_compact_cells(xs)";
