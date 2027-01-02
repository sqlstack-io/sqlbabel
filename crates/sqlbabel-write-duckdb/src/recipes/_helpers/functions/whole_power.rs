//! `whole_power`: DuckDB's SQL for 2 or 10 to the power of a whole number, which stops at the largest number.

use sqlbabel_tree::operations::main::sql::capped_power::capped_power;
use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// The answer's type.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: false,
};

/// Its power is exact for every one that fits.
pub(crate) fn whole_power(base: u8, value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    column_type(value)?;
    if result != ANSWER {
        return None;
    }
    capped_power(
        base,
        result,
        ["CAST(", " AS UBIGINT)"],
        vec![
            Piece::Sql("CAST(pow("),
            Piece::Number(base.into()),
            Piece::Sql(", "),
            Piece::Operand(0),
            Piece::Sql(") AS UBIGINT)"),
        ],
    )
}
