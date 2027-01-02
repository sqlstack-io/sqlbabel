//! `hold`: a recipe in which PostgreSQL works each operand out once.

use sqlbabel_tree::operations::main::sql::with_names::with_names;
use sqlbabel_tree::writing::models::Piece;

/// Names the operands in a sub-select.
pub fn hold(operands: usize, recipe: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("(SELECT ")];
    pieces.extend(with_names(recipe, ["l", "r"].map(Piece::Sql)));
    pieces.extend([
        Piece::Sql(" FROM (SELECT "),
        Piece::Operand(0),
        Piece::Sql(" AS l"),
    ]);
    if operands > 1 {
        pieces.extend([Piece::Sql(", "), Piece::Operand(1), Piece::Sql(" AS r")]);
    }
    pieces.push(Piece::Sql(") z)"));
    pieces
}
