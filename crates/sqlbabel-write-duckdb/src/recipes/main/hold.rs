//! `hold`: a recipe in which DuckDB works each operand out once.

use sqlbabel_tree::operations::main::sql::with_names::with_names;
use sqlbabel_tree::writing::models::Piece;

/// Names the operands with a lambda over a list of one. Without parentheses, `z.l` could be a column of a table called `z`.
pub fn hold(operands: usize, recipe: Vec<Piece>) -> Vec<Piece> {
    let (open, names, close) = if operands == 1 {
        (
            vec![Piece::Sql("list_transform(["), Piece::Operand(0)],
            ["z", "z"],
            "], lambda z: ",
        )
    } else {
        (
            vec![
                Piece::Sql("list_transform([{l: "),
                Piece::Operand(0),
                Piece::Sql(", r: "),
                Piece::Operand(1),
            ],
            ["(z).l", "(z).r"],
            "}], lambda z: ",
        )
    };
    let mut pieces = open;
    pieces.push(Piece::Sql(close));
    pieces.extend(with_names(recipe, names.map(Piece::Sql)));
    pieces.push(Piece::Sql(")[1]"));
    pieces
}
