//! `round`: PostgreSQL's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operation, PastRounding, Rounding};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::decimal_root::decimal_root;

/// A decimal, or PostgreSQL's own quotient or root. `None` for any other operation.
pub(crate) fn round_decimal(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        } => round(value, digits, rounding, result),
        Operation::RoundQuotient {
            digits, rounding, ..
        } => round_quotient(digits, rounding),
        Operation::DecimalRoot {
            digits, below_zero, ..
        } => decimal_root(digits, below_zero),
        _ => None,
    }
}

/// PostgreSQL rounds halves away from zero and cuts off. The other ways start from the cut-off number. A tie is told by an exact remainder, because a divide would lose digits. Digits past the value's own change nothing.
fn round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let own = cast(vec![Piece::Operand(0)], value);
    if i16::from(digits) >= i16::from(value.scale) {
        return Some(cast(own, result));
    }
    Some(cast(rounded(own, digits, rounding)?, result))
}

/// A divide rounded as PostgreSQL does it, in its own type. FLOOR and CEIL take no digits.
fn round_quotient(digits: u8, rounding: Rounding) -> Option<Vec<Piece>> {
    let own = vec![Piece::Operand(0)];
    let Ok(digits) = i8::try_from(digits) else {
        return None;
    };
    match (rounding, digits) {
        (Rounding::HalfAwayFromZero | Rounding::TowardZero, _) => rounded(own, digits, rounding),
        (Rounding::Down, 0) => Some(filled("FLOOR(#)")),
        (Rounding::Up, 0) => Some(filled("CEIL(#)")),
        _ => None,
    }
}

/// `own`, a decimal or a whole number, rounded to fewer digits than it has.
pub(crate) fn rounded(own: Vec<Piece>, digits: i8, rounding: Rounding) -> Option<Vec<Piece>> {
    let cut = || called("TRUNC(", vec![Piece::Sql("v")], digits);
    let from_cut = |chosen: Vec<Piece>| {
        joined([
            vec![Piece::Sql("(SELECT ")],
            chosen,
            vec![Piece::Sql(" FROM (SELECT ")],
            own.clone(),
            vec![Piece::Sql(" AS v) AS r)")],
        ])
    };
    let moved = |sign: &'static str, compare: &'static str| {
        Some(from_cut(joined([
            cut(),
            vec![
                Piece::Sql(sign),
                Piece::Sql("CASE WHEN v "),
                Piece::Sql(compare),
            ],
            cut(),
            vec![Piece::Sql(" THEN ")],
            step_sql(1, digits)?,
            vec![Piece::Sql(" ELSE 0 END")],
        ])))
    };
    Some(match rounding {
        Rounding::HalfAwayFromZero => called("ROUND(", own, digits),
        Rounding::TowardZero => called("TRUNC(", own, digits),
        Rounding::Down => moved(" - ", "< ")?,
        Rounding::Up => moved(" + ", "> ")?,
        Rounding::HalfToEven => from_cut(joined([
            vec![Piece::Sql("CASE WHEN ABS(v % ")],
            step_sql(2, digits)?,
            vec![Piece::Sql(") = ")],
            step_sql(5, digits.checked_add(1)?)?,
            vec![Piece::Sql(" THEN ")],
            cut(),
            vec![Piece::Sql(" ELSE ")],
            called("ROUND(", vec![Piece::Sql("v")], digits),
            vec![Piece::Sql(" END")],
        ])),
    })
}

/// `value` through a function that takes the digits to keep.
fn called(function: &'static str, value: Vec<Piece>, digits: i8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(")"));
    pieces
}

/// Its parts in order.
fn joined<const N: usize>(parts: [Vec<Piece>; N]) -> Vec<Piece> {
    parts.into_iter().flatten().collect()
}

/// `value` as an exact number of this type.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMERIC("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
