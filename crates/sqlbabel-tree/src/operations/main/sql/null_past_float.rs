//! `null_past_float`: SQL that gives NULL where two finite numbers make infinity.

use crate::operations::main::sql::operator_sql::operator_sql;
use crate::operations::models::Operator;
use crate::writing::models::Piece;

/// The operator's own answer, which is infinity when it is too large, and NULL there unless a side is infinite or NaN itself. `infinite` and `finite` are the SQL before and after the number each looks at.
#[must_use]
pub fn null_past_float(
    operator: Operator,
    infinite: [&'static str; 2],
    finite: [&'static str; 2],
) -> Vec<Piece> {
    let answer = [
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    let mut pieces = vec![Piece::Sql("CASE WHEN "), Piece::Sql(infinite[0])];
    pieces.extend(answer);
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
    pieces.extend(answer);
    pieces.push(Piece::Sql(" END"));
    pieces
}
