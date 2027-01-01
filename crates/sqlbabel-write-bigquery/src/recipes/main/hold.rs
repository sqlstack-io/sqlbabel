//! `hold`: a recipe in which BigQuery works each operand out once.

use sqlbabel_tree::operations::main::sql::with_names::with_names;
use sqlbabel_tree::writing::models::Piece;

/// Names the operands in a sub-select. It leaves a branch of `CASE` that is not taken alone, which a row read out of an array does not. BigQuery refuses one around an aggregate.
pub fn hold(operands: usize, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if !(1..=2).contains(&operands) {
        return None;
    }
    let mut pieces = vec![Piece::Sql("(SELECT ")];
    pieces.extend(with_names(recipe, ["l", "r"]));
    pieces.extend([
        Piece::Sql(" FROM (SELECT "),
        Piece::Operand(0),
        Piece::Sql(" AS l"),
    ]);
    if operands == 2 {
        pieces.extend([Piece::Sql(", "), Piece::Operand(1), Piece::Sql(" AS r")]);
    }
    pieces.push(Piece::Sql(") z)"));
    Some(pieces)
}
