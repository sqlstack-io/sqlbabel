//! `needless_nullif`: a divisor that is written in the query and is not zero needs no `NULLIF`.

use crate::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use crate::tree::models::Node;
use crate::writing::models::Piece;

/// `pieces` with such a divisor as it is. `NULLIF` would also give it another type: DuckDB then divides a TINYINT by -1 into an INTEGER.
pub(crate) fn without_needless_nullif(pieces: &[Piece], operands: &[Node]) -> Vec<Piece> {
    let mut kept: Vec<Piece> = Vec::with_capacity(pieces.len());
    let mut rest = pieces;
    while let [first, others @ ..] = rest {
        rest = match rest {
            [
                Piece::Sql("NULLIF("),
                divisor @ Piece::Operand(position),
                Piece::Sql(", "),
                Piece::Number(0),
                Piece::Sql(")"),
                after @ ..,
            ] if operands.get(*position).is_some_and(is_nonzero_number) => {
                kept.push(*divisor);
                after
            }
            _ => {
                kept.push(*first);
                others
            }
        };
    }
    kept
}
