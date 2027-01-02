//! What the operations share.

use crate::writing::models::Piece;

/// A zero for each place a decimal can have.
pub(crate) const ZEROS: &str = "00000000000000000000000000000000000000";
/// The most bits a whole number has that is tested against the ends of its type.
pub(crate) const MOST_TESTED_BITS: u16 = 64;
/// The first exponent from which 2^52 times the divisor of an exact remainder is not asked about. From there every quotient is exact without it.
pub(crate) const WITHOUT_LIMIT: i16 = 971;
/// The most bits of a whole number that every warehouse reads as plain digits.
pub(crate) const LONGEST_PLAIN: u16 = 64;
/// How the SQL of a divide that answers zero starts.
pub(crate) const ZERO_CASE: Piece = Piece::Sql("CASE WHEN (");
/// The digits of a decimal's power that PostgreSQL never drops.
pub(crate) const SURE_POWER_DIGITS: u8 = 16;
