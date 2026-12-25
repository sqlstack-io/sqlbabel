//! How converted SQL marks the steps it computes until the markers are stripped.

/// What opens a step marker; a private-use character no converted SQL holds once markers are stripped.
pub const MARKER_OPEN: char = '\u{E000}';
/// The hex digits of the nonce every step marker carries after its opening delimiter.
pub const NONCE_DIGITS: usize = 16;
/// What closes a step marker.
pub const MARKER_CLOSE: char = '\u{E001}';
/// The tag of a marker opening a site's lowering, followed by the site's index.
pub const SITE_TAG: char = 's';
/// The tag of a marker opening one of a site's operands, followed by the site's index, a dot and the operand's position.
pub const OPERAND_TAG: char = 'o';
/// What precedes the tag of a closing marker.
pub const CLOSING: char = '/';
/// The writers that lower steps, each with its own proofs under `steps/<writer>/` in the evidence.
pub const STEP_WRITERS: &[&str] = &["bigquery", "clickhouse", "databricks"];
/// The function a writer's input calls in place of a site it lowers: the step id as a string, then the operands in the step's order.
pub const STEP_CALL: &str = "sqlbabel_step";
/// Where DuckDB's DECIMAL changes storage: 16, 32, 64 and 128 bits.
pub const DUCKDB_WIDTHS: crate::steps::models::WidthThresholds =
    crate::steps::models::WidthThresholds {
        precision: &[4, 9, 18, 38],
        scale: &[],
    };
