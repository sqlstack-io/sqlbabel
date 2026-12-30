//! The size limit.

/// The most characters one operation may add to the SQL, counting each operand's text once.
pub const MAX_ADDED_CHARACTERS: usize = 1_000;
