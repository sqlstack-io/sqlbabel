//! `first_decimal`: SQL that cuts a 64-bit number to decimals, with the numbers that need none of it.

use crate::operations::main::sql::filled_numbers::filled_numbers;
use crate::writing::models::Piece;

/// The powers of ten whose 64-bit number is a little less than the decimal, such as 1e-6, so it is cut to zero too.
const STORED_BELOW: [u8; 2] = [6, 7];

/// `cut`, with a zero signed as the number for one below the first decimal kept, and a number without decimals as it is. It reads the same on Snowflake, Databricks and PostgreSQL.
pub fn first_decimal(decimals: u8, cut: Vec<Piece>) -> Option<Vec<Piece>> {
    let text = if STORED_BELOW.contains(&decimals) {
        "CASE WHEN ABS(#) <= 1e-{0} THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN "
    } else {
        "CASE WHEN ABS(#) < 1e-{0} THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN "
    };
    let mut pieces = filled_numbers(text, &[decimals.into()])?;
    pieces.extend(cut);
    pieces.extend(filled_numbers(" ELSE # END", &[])?);
    Some(pieces)
}
