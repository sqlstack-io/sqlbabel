//! `round`: DuckDB's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::main::sql::step_sql::step_sql;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// DuckDB's `floor` and `ceil` take no digits, so those start from the cut-off number. Digits past the value's own change nothing.
pub(crate) fn round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    if value.precision.max(result.precision) > MAX_PRECISION {
        return None;
    }
    let own = cast(vec![Piece::Operand(0)], value);
    if i16::from(digits) >= i16::from(value.scale) {
        return Some(cast(own, result));
    }
    let cut = || called("trunc(", vec![Piece::Sql("v")], digits);
    let moved = |sign: &'static str, compare: &'static str| {
        Some(joined([
            vec![Piece::Sql("list_transform([")],
            cast(vec![Piece::Operand(0)], value),
            vec![Piece::Sql("], lambda v: ")],
            cut(),
            vec![
                Piece::Sql(sign),
                Piece::Sql("CASE WHEN v "),
                Piece::Sql(compare),
            ],
            cut(),
            vec![Piece::Sql(" THEN ")],
            cast(step_sql(1, digits)?, result),
            vec![Piece::Sql(" ELSE 0 END)[1]")],
        ]))
    };
    let rounded = match rounding {
        Rounding::HalfAwayFromZero => called("round(", own, digits),
        Rounding::HalfToEven => called("round_even(", own, digits),
        Rounding::TowardZero => called("trunc(", own, digits),
        Rounding::Down => moved(" - ", "< ")?,
        Rounding::Up => moved(" + ", "> ")?,
    };
    Some(cast(rounded, result))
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
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}
