//! `bucket_function`: SQL for a warehouse's own bucket function.

use crate::writing::models::Piece;

/// A warehouse's own function: `open`, the first operand, `between`, the bounds and `close`.
#[must_use]
pub fn bucket_function([open, between, close]: [&'static str; 3], bounds: u16) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(open), Piece::Operand(0)];
    for bound in 1..=usize::from(bounds) {
        pieces.push(Piece::Sql(if bound == 1 { between } else { ", " }));
        pieces.push(Piece::Operand(bound));
    }
    pieces.push(Piece::Sql(close));
    pieces
}
