//! How converted SQL marks the steps it computes until the markers are stripped.

/// What opens a step marker; a private-use character no converted SQL holds once markers are stripped.
pub const MARKER_OPEN: char = '\u{E000}';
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
