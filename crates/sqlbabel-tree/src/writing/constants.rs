//! The size limit.

/// The most characters one operation may add to the SQL, counting each operand's text once.
pub const MAX_ADDED_CHARACTERS: usize = 1_000;
/// Digits a BigQuery NUMERIC holds before the point.
pub(crate) const NUMERIC_WHOLE: usize = 29;
/// Digits a BigQuery NUMERIC holds after the point.
pub(crate) const NUMERIC_SCALE: usize = 9;
/// A zero for each place a decimal can have.
pub(crate) const ZEROS: &str = "00000000000000000000000000000000000000";
