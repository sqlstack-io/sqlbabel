//! `signed_remainder`: a remainder with the sign an operation asks for.

use crate::operations::models::RemainderSign;
use crate::writing::models::Piece;

/// `remainder`, which has the dividend's sign, moved up by the size of `divisor` where `sign` wants it. Nothing on the way is larger than the divisor, so no type fails. `None` for a sign that can wrap round, which only Databricks has.
pub fn signed_remainder(
    sign: RemainderSign,
    remainder: Vec<Piece>,
    divisor: Vec<Piece>,
) -> Option<Vec<Piece>> {
    let parts: &[Part] = match sign {
        RemainderSign::Dividend => return Some(remainder),
        RemainderSign::NegativeWhenBothAreOrWraps => return None,
        RemainderSign::NeverNegative => &[
            Part::Text("CASE WHEN "),
            Part::Remainder,
            Part::Text(" >= 0 THEN "),
            Part::Remainder,
            Part::Text(" WHEN "),
            Part::Divisor,
            Part::Text(" < 0 THEN "),
            Part::Remainder,
            Part::Text(" - "),
            Part::Divisor,
            Part::Text(" ELSE "),
            Part::Remainder,
            Part::Text(" + "),
            Part::Divisor,
            Part::Text(" END"),
        ],
        RemainderSign::NegativeWhenBothAre => &[
            Part::Text("CASE WHEN "),
            Part::Remainder,
            Part::Text(" < 0 AND "),
            Part::Divisor,
            Part::Text(" > 0 THEN "),
            Part::Remainder,
            Part::Text(" + "),
            Part::Divisor,
            Part::Text(" ELSE "),
            Part::Remainder,
            Part::Text(" END"),
        ],
    };
    let pieces = parts.iter().flat_map(|part| match part {
        Part::Text(text) => vec![Piece::Sql(text)],
        Part::Remainder => remainder.clone(),
        Part::Divisor => divisor.clone(),
    });
    Some(pieces.collect())
}

/// A part of that SQL.
enum Part {
    /// SQL as it is.
    Text(&'static str),
    /// The remainder.
    Remainder,
    /// The divisor.
    Divisor,
}
