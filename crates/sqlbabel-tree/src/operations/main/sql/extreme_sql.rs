//! `extreme_sql`: the greatest or the least of two values, written with a warehouse's own functions.

use crate::operations::_helpers::extreme_sides::exact_sides;
use crate::operations::main::sql::filled::filled;
use crate::operations::models::{ExtremeFunctions, ExtremeOf, NanBeside, Nulls, Operation, Pick};
use crate::writing::models::Piece;

/// `functions` around both sides. In floating point they must take NaN to be the greatest number: where it is not wanted so, the other function on both sides with their signs changed gives the other rule. A NaN that gives the first side needs comparisons instead. `None` where a NULL would have to be skipped by functions that keep it.
pub fn extreme_sql(operation: Operation, functions: ExtremeFunctions) -> Option<Vec<Piece>> {
    let Operation::Extreme { pick, nulls, value } = operation else {
        return None;
    };
    let (turned, [first, second]) = match value {
        ExtremeOf::Float {
            nan: NanBeside::First,
            ..
        } => return (nulls == Nulls::NullIfAny).then(|| first_beside_nan(pick)),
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
        (Nulls::Skipped, Nulls::Skipped) => Some(pieces),
        (Nulls::Skipped, _) => None,
        (_, Nulls::Skipped) => Some(unless_null(nulls, pieces)),
        _ => Some(pieces),
    }
}

/// The second side where it is past the first and neither is NaN, and otherwise the first. NaN counts as the greatest number, so only one side has to be looked at.
fn first_beside_nan(pick: Pick) -> Vec<Piece> {
    filled(match pick {
        Pick::Greatest => {
            "CASE WHEN @ IS NULL OR @ > # AND @ <> CAST('NaN' AS FLOAT) THEN @ ELSE # END"
        }
        Pick::Least => {
            "CASE WHEN @ IS NULL OR @ < # AND # <> CAST('NaN' AS FLOAT) THEN @ ELSE # END"
        }
    })
}

/// `answer`, or NULL when a side that `nulls` names is.
fn unless_null(nulls: Nulls, answer: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CASE WHEN ")];
    if nulls != Nulls::NullIfSecond {
        pieces.push(Piece::Operand(0));
    }
    if nulls == Nulls::NullIfAny {
        pieces.push(Piece::Sql(" IS NOT NULL AND "));
    }
    if nulls != Nulls::NullIfFirst {
        pieces.push(Piece::Operand(1));
    }
    pieces.push(Piece::Sql(" IS NOT NULL THEN "));
    pieces.extend(answer);
    pieces.push(Piece::Sql(" END"));
    pieces
}
