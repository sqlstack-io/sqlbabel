//! `count_bits`: Snowflake's SQL for how many bits of a whole number are 1.

use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::main::column_type::column_type;

/// Snowflake has no such function, so its bits are added up. The number goes in an array first: a column named like one of the lambda's own names would be taken for that. A wider answer needs no cast.
pub(crate) fn count_bits(value: WholeType, counted: u16) -> Option<Vec<Piece>> {
    column_type(value)?;
    Some(vec![
        Piece::Sql("REDUCE(ARRAY_GENERATE_RANGE(0, "),
        Piece::Number(counted.into()),
        Piece::Sql("), ["),
        Piece::Operand(0),
        Piece::Sql(", 0], (s, i) -> [s[0], s[1] + GETBIT(s[0]::NUMBER(38,0), i)])[1]::NUMBER(3,0)"),
    ])
}
