//! `null_past_float`: SQL that gives NULL where two finite numbers make infinity.

use crate::writing::models::Piece;

/// `answer`, which is infinity when it is too large, and NULL there unless a side is infinite or NaN itself. `infinite` and `finite` are the SQL before and after the number each looks at.
#[must_use]
pub fn null_past_float(
    answer: &[Piece],
    infinite: [&'static str; 2],
    finite: [&'static str; 2],
) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CASE WHEN "), Piece::Sql(infinite[0])];
    pieces.extend_from_slice(answer);
    pieces.push(Piece::Sql(infinite[1]));
    for side in [0, 1] {
        pieces.extend([
            Piece::Sql(" AND "),
            Piece::Sql(finite[0]),
            Piece::Operand(side),
            Piece::Sql(finite[1]),
        ]);
    }
    pieces.push(Piece::Sql(" THEN NULL ELSE "));
    pieces.extend_from_slice(answer);
    pieces.push(Piece::Sql(" END"));
    pieces
}
