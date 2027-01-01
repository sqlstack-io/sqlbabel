//! The limits.

/// The most characters one operation may add to the SQL, counting each operand's text once.
pub const MAX_ADDED_CHARACTERS: usize = 1_000;
/// The most operands that can be worked out once and then used by name.
pub(crate) const MAX_HELD_OPERANDS: usize = 2;
/// Digits a BigQuery NUMERIC holds before the point.
pub(crate) const NUMERIC_WHOLE: usize = 29;
/// Digits a BigQuery NUMERIC holds after the point.
pub(crate) const NUMERIC_SCALE: usize = 9;
