//! `hold`: a recipe in which Databricks works each operand out once.

use sqlbabel_tree::operations::main::sql::with_names::with_names;
use sqlbabel_tree::writing::models::Piece;

/// Names the operands with a lambda over an array of one.
pub fn hold(operands: usize, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if !(1..=2).contains(&operands) {
        return None;
    }
    let (open, names, close) = if operands == 1 {
        (
            vec![Piece::Sql("TRANSFORM(ARRAY("), Piece::Operand(0)],
            ["z", "z"],
            "), z -> ",
        )
    } else {
        (
            vec![
                Piece::Sql("TRANSFORM(ARRAY(STRUCT("),
                Piece::Operand(0),
                Piece::Sql(" AS l, "),
                Piece::Operand(1),
                Piece::Sql(" AS r"),
            ],
            ["z.l", "z.r"],
            ")), z -> ",
        )
    };
    let mut pieces = open;
    pieces.push(Piece::Sql(close));
    pieces.extend(with_names(recipe, names));
    pieces.push(Piece::Sql(")[0]"));
    Some(pieces)
}
