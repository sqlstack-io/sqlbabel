//! `hold`: a recipe in which ClickHouse works each operand out once.

use sqlbabel_tree::operations::main::sql::with_names::with_names;
use sqlbabel_tree::writing::models::Piece;

/// Names the operands with a lambda over arrays of one.
pub fn hold(operands: usize, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if !(1..=2).contains(&operands) {
        return None;
    }
    let (open, close) = if operands == 1 {
        ("arrayMap(l -> ", "])[1]")
    } else {
        ("arrayMap((l, r) -> ", "])[1]")
    };
    let mut pieces = vec![Piece::Sql(open)];
    pieces.extend(with_names(recipe, ["l", "r"]));
    pieces.extend([Piece::Sql(", ["), Piece::Operand(0)]);
    if operands == 2 {
        pieces.extend([Piece::Sql("], ["), Piece::Operand(1)]);
    }
    pieces.push(Piece::Sql(close));
    Some(pieces)
}
