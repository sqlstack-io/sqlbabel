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
/// Where each writer, with DuckDB, changes how it stores a NUMBER: DuckDB at 4, 9, 18 and 38 digits (16 to 128 bits), Databricks past 18 (a long to a big decimal), ClickHouse at 9, 18 and 38 (Decimal32 to Decimal256) and BigQuery past 29 digits or scale 9 (NUMERIC to BIGNUMERIC).
pub const STEP_WIDTHS: &[(&str, crate::steps::models::WidthThresholds)] = &[
    (
        "bigquery",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 29, 38],
            scale: &[9],
        },
    ),
    (
        "clickhouse",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 38],
            scale: &[],
        },
    ),
    (
        "databricks",
        crate::steps::models::WidthThresholds {
            precision: &[4, 9, 18, 38],
            scale: &[],
        },
    ),
];
/// The most digits a NUMBER holds.
pub const NUMBER_DIGITS: u8 = 38;
/// How many hex digits of a type class key's SHA-256 name the class's proof directory.
pub const CLASS_DIR_DIGITS: usize = 16;
