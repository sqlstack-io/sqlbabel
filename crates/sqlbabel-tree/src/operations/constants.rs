//! What the operations share.

/// A zero for each place a decimal can have.
pub(crate) const ZEROS: &str = "00000000000000000000000000000000000000";
/// The most bits a whole number has that is tested against the ends of its type.
pub(crate) const MOST_TESTED_BITS: u16 = 64;
