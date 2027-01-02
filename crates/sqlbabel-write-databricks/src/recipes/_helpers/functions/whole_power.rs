//! `whole_power`: Databricks's SQL for 2 or 10 to the power of a whole number, which stops at the largest number.

use sqlbabel_tree::operations::main::sql::capped_power::capped_power;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The answer's type.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: false,
};

/// The cast of a power of 2 to a decimal keeps 17 digits, so the number is written in base 2 and turned to base 10.
pub(crate) fn whole_power(base: u8, value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    column_type(value)?;
    if result != ANSWER {
        return None;
    }
    capped_power(
        base,
        result,
        ["", ""],
        match base {
            2 => filled("CAST(CONV(RPAD('1', CAST(# AS INT) + 1, '0'), 2, 10) AS DECIMAL(20,0))"),
            _ => filled("CAST(POWER(10, #) AS DECIMAL(20,0))"),
        },
    )
}
