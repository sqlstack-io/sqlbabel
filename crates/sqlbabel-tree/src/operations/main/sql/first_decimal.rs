//! `first_decimal`: SQL that cuts a 64-bit number to decimals, with the numbers that need none of it.

use crate::operations::main::sql::filled_numbers::filled_numbers;
use crate::writing::models::Piece;

/// `cut`, with a zero signed as the number for one below the first decimal kept, and a number without decimals as it is. The 64-bit numbers of 1e-6 and 1e-7 are a little less than the decimals, so they are cut to zero too. It reads the same on Snowflake, Databricks and PostgreSQL.
pub fn first_decimal(decimals: u8, cut: Vec<Piece>) -> Option<Vec<Piece>> {
    let text = if matches!(decimals, 6 | 7) {
        "CASE WHEN ABS(#) <= 1e-{0} THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN "
    } else {
        "CASE WHEN ABS(#) < 1e-{0} THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN "
    };
    let mut pieces = filled_numbers(text, &[decimals.into()])?;
    pieces.extend(cut);
    pieces.extend(filled_numbers(" ELSE # END", &[])?);
    Some(pieces)
}
