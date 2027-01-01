//! `sqrt` of a numeric.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{BelowZero, RootDigits};
use sqlbabel_tree::writing::models::Piece;

/// PostgreSQL picks the digits itself. A numeric of 40 decimals makes it keep enough to round only once at the 9th. `None` for a rule it does not have.
pub(crate) fn decimal_root(digits: RootDigits, below_zero: BelowZero) -> Option<Vec<Piece>> {
    match (digits, below_zero) {
        (RootDigits::ByValue, BelowZero::Error) => Some(filled("SQRT(#)")),
        (RootDigits::Nine, BelowZero::Error) => {
            Some(filled("ROUND(SQRT(CAST(# AS NUMERIC(69,40))), 9)"))
        }
        (RootDigits::Nine, BelowZero::Null) => Some(filled(
            "CASE WHEN # < 0 THEN NULL ELSE ROUND(SQRT(CAST(# AS NUMERIC(69,40))), 9) END",
        )),
        _ => None,
    }
}
