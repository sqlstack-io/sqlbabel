//! `extreme_sql`: the greatest or the least of two values, written with a warehouse's own functions.

use crate::operations::_helpers::extreme_sides::exact_sides;
use crate::operations::models::{
    ExtremeFunctions, ExtremeOf, FloatWidth, NanBeside, Nulls, Operation, Pick,
};
use crate::writing::models::Piece;

/// `functions` around both sides. In floating point they must take NaN to be the greatest number: the other rule for it comes from the other function on both sides with their signs changed. `None` for 32-bit numbers, and where a NULL would have to be skipped by functions that keep it.
pub fn extreme_sql(operation: Operation, functions: ExtremeFunctions) -> Option<Vec<Piece>> {
    let Operation::Extreme { pick, nulls, value } = operation else {
        return None;
    };
    let (turned, [first, second]) = match value {
        ExtremeOf::Float {
            width: FloatWidth::Single,
            ..
        } => return None,
        ExtremeOf::Float { nan, .. } => (
            (pick == Pick::Greatest) != (nan == NanBeside::Wins),
            [vec![Piece::Operand(0)], vec![Piece::Operand(1)]],
        ),
        ExtremeOf::Exact {
            left,
            right,
            result,
        } => (false, exact_sides([left, right], result, functions)?),
    };
    let (open, between) = match (pick == Pick::Greatest, turned) {
        (true, false) => (vec![functions.greatest], ", "),
        (false, false) => (vec![functions.least], ", "),
        (true, true) => (vec!["-", functions.least, "-"], ", -"),
        (false, true) => (vec!["-", functions.greatest, "-"], ", -"),
    };
    let mut pieces: Vec<Piece> = open.into_iter().map(Piece::Sql).collect();
    pieces.extend(first);
    pieces.push(Piece::Sql(between));
    pieces.extend(second);
    pieces.push(Piece::Sql(functions.close));
    match (nulls, functions.nulls) {
        (Nulls::Skipped, Nulls::NullIfAny) => None,
        (Nulls::NullIfAny, Nulls::Skipped) => Some(unless_null(pieces)),
        _ => Some(pieces),
    }
}

/// `answer`, or NULL when either side is.
fn unless_null(answer: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" IS NOT NULL AND "),
        Piece::Operand(1),
        Piece::Sql(" IS NOT NULL THEN "),
    ];
    pieces.extend(answer);
    pieces.push(Piece::Sql(" END"));
    pieces
}
