//! `signed_remainder`: a remainder with the sign an operation asks for.

use crate::operations::models::RemainderSign;
use crate::writing::models::Piece;

/// `remainder`, which has the dividend's sign, moved up by the size of `divisor` where `sign` wants it. Nothing on the way is larger than the divisor, so no type fails. `None` for a sign that can wrap round, which only Databricks has. In the text below, `#` is the remainder and `@` the divisor.
pub fn signed_remainder(
    sign: RemainderSign,
    remainder: Vec<Piece>,
    divisor: Vec<Piece>,
) -> Option<Vec<Piece>> {
    let text: &'static str = match sign {
        RemainderSign::Dividend => return Some(remainder),
        RemainderSign::NegativeWhenBothAreOrWraps => return None,
        RemainderSign::NeverNegative => {
            "CASE WHEN # >= 0 THEN # WHEN @ < 0 THEN # - @ ELSE # + @ END"
        }
        RemainderSign::NegativeWhenBothAre => "CASE WHEN # < 0 AND @ > 0 THEN # + @ ELSE # END",
    };
    let mut pieces: Vec<Piece> = Vec::new();
    for part in text.split_inclusive(['#', '@']) {
        pieces.push(Piece::Sql(part.trim_end_matches(['#', '@'])));
        if part.ends_with('#') {
            pieces.extend(remainder.iter().copied());
        } else if part.ends_with('@') {
            pieces.extend(divisor.iter().copied());
        }
    }
    Some(pieces)
}
