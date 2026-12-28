//! Spatial index encodings.

/// Base-32 alphabet in geohash bit order.
pub const GEOHASH_DIGITS: &str = "0123456789bcdefghjkmnpqrstuvwxyz";

/// Four bits encode the resolution.
pub const LEVEL: &str = "((c >> 52) & 15)";
/// Twelve base cells have a missing child direction.
pub const PENTAGON_BASE: &str = "((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117)";

/// DuckDB's native compaction of the checked cell list `xs`.
pub const H3_COMPACT_CELLS: &str = "h3_compact_cells(xs)";

/// A WKT coordinate the reader accepts: up to three whole and nine fractional digits.
pub const H3_WKT_COORD: &str = r"-?[0-9]{1,3}(?:\.[0-9]{1,9})?";

/// The disk of a checked H3 cell, through distance two.
pub const H3_GRID_DISK: &str = "duckdb.h3_grid_disk";

/// Native compaction or expansion of a validated H3 cell list.
pub const H3_CELL_LIST: &str = "duckdb.h3_cell_list";

/// Cells centered in or overlapping a bounded polygon.
pub const H3_POLYGON: &str = "duckdb.h3_polygon";
/// Shape check shared by ordinary DuckDB recognition and the registered step.
pub const POLYGON_GUARD: &str = "Expected a small triangular or rectangular H3 polygon";

/// Guard against observing the ordering of an H3 set.
pub const H3_ORDERED: &str = "duckdb.h3_ordered";

/// Count or test membership of children of an H3 cell.
pub const H3_CHILDREN: &str = "duckdb.h3_children";
/// Resolution outside the hierarchy.
pub const RESOLUTION_GUARD: &str = "sqlbabel:100415#?: Invalid H3 target resolution";
/// Invalid parent cell.
pub const CELL_GUARD: &str = "Expected a valid H3 cell";
/// The reader supports two levels of descendants.
pub const CHILD_LEVELS_GUARD: &str = "Expected at most two H3 child levels";
