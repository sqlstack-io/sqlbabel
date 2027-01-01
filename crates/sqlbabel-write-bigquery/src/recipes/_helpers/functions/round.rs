//! `round`: BigQuery's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operation, PastRounding, Rounding};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::arithmetic::{BIGNUMERIC, NUMERIC};
use crate::recipes::_helpers::operators::exact_divide::{fits_bignumeric, fits_numeric};

/// The SQL for rounding a decimal that BigQuery's types hold, with an error or NULL for an answer too large. `None` for any other operation.
pub(crate) fn round(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Round {
        value,
        digits,
        rounding,
        result,
        past,
    } = operation
    else {
        return None;
    };
    if !fits_bignumeric(result) || !fits_bignumeric(value) {
        return None;
    }
    match past {
        PastRounding::Error => plain_round(value, digits, rounding, result),
        PastRounding::Null => safe_round(value, digits, rounding, result),
        PastRounding::Wraps | PastRounding::WrapsBeforeCut | PastRounding::MultipleBelow => None,
    }
}

/// BigQuery's `FLOOR` and `CEIL` take no digits, so those start from the cut-off number. Rounding a BIGNUMERIC's halves to even before the point overlooks its decimals, so a tie is told by the remainder there. Digits past the value's own change nothing.
fn plain_round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let own = cast(vec![Piece::Operand(0)], value);
    if i16::from(digits) >= i16::from(value.scale) {
        return Some(cast(own, result));
    }
    Some(cast(rounded(own, value, digits, rounding)?, result))
}

/// The same with NULL for an answer too large, by BigQuery's own function. `None` where it has none, or answers in another type.
fn safe_round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    let is_numeric = fits_numeric(value);
    if result != if is_numeric { NUMERIC } else { BIGNUMERIC } {
        return None;
    }
    let own = cast(vec![Piece::Operand(0)], value);
    match rounding {
        Rounding::HalfAwayFromZero => Some(called("SAFE.ROUND(", own, digits, ")")),
        Rounding::HalfToEven if is_numeric => {
            Some(called("SAFE.ROUND(", own, digits, ", 'ROUND_HALF_EVEN')"))
        }
        Rounding::Down if digits == 0 => Some(joined([
            vec![Piece::Sql("SAFE.FLOOR(")],
            own,
            vec![Piece::Sql(")")],
        ])),
        Rounding::Up if digits == 0 => Some(joined([
            vec![Piece::Sql("SAFE.CEIL(")],
            own,
            vec![Piece::Sql(")")],
        ])),
        _ => None,
    }
}

/// `own`, a number of type `value`, rounded to fewer digits than it has.
pub(crate) fn rounded(
    own: Vec<Piece>,
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    let cut = || called("TRUNC(", vec![Piece::Sql("v")], digits, ")");
    let from_cut = |chosen: Vec<Piece>| {
        joined([
            vec![Piece::Sql("(SELECT ")],
            chosen,
            vec![Piece::Sql(" FROM UNNEST([")],
            own.clone(),
            vec![Piece::Sql("]) AS v)")],
        ])
    };
    let moved = |sign: &'static str, compare: &'static str| {
        Some(from_cut(joined([
            cut(),
            vec![Piece::Sql(sign), Piece::Sql("IF(v "), Piece::Sql(compare)],
            cut(),
            vec![Piece::Sql(", BIGNUMERIC '")],
            step_sql(1, digits)?,
            vec![Piece::Sql("', 0)")],
        ])))
    };
    Some(match rounding {
        Rounding::HalfAwayFromZero => called("ROUND(", own, digits, ")"),
        Rounding::TowardZero => called("TRUNC(", own, digits, ")"),
        Rounding::Down => moved(" - ", "< ")?,
        Rounding::Up => moved(" + ", "> ")?,
        Rounding::HalfToEven if digits < 0 && !fits_numeric(value) => from_cut(joined([
            vec![Piece::Sql("IF(ABS(MOD(v, BIGNUMERIC '")],
            step_sql(2, digits)?,
            vec![Piece::Sql("')) = BIGNUMERIC '")],
            step_sql(5, digits.checked_add(1)?)?,
            vec![Piece::Sql("', ")],
            cut(),
            vec![Piece::Sql(", ")],
            called("ROUND(", vec![Piece::Sql("v")], digits, ")"),
            vec![Piece::Sql(")")],
        ])),
        Rounding::HalfToEven => called("ROUND(", own, digits, ", 'ROUND_HALF_EVEN')"),
    })
}

/// `value` through a function that takes the digits to keep.
fn called(function: &'static str, value: Vec<Piece>, digits: i8, end: &'static str) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(end));
    pieces
}

/// Its parts in order.
fn joined<const N: usize>(parts: [Vec<Piece>; N]) -> Vec<Piece> {
    parts.into_iter().flatten().collect()
}

/// `value` as the smaller of BigQuery's two exact types that holds this one.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let end = if fits_numeric(kind) {
        " AS NUMERIC)"
    } else {
        " AS BIGNUMERIC)"
    };
    joined([vec![Piece::Sql("CAST(")], value, vec![Piece::Sql(end)]])
}
