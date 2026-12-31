//! `bucket_sql`: SQL for a bucket number, which reads the same on every warehouse but for its check for NaN.

use crate::writing::models::Piece;

/// A warehouse's own function: `open`, the first operand, `between`, the bounds and `close`.
#[must_use]
pub fn bucket_function([open, between, close]: [&'static str; 3], bounds: u16) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(open), Piece::Operand(0)];
    for bound in 1..=usize::from(bounds) {
        pieces.push(Piece::Sql(if bound == 1 { between } else { ", " }));
        pieces.push(Piece::Operand(bound));
    }
    pieces.push(Piece::Sql(close));
    pieces
}

/// How many of the `bounds` bounds the first operand has reached. NULL is looked for first, because Databricks can say that it is below a bound its type could never reach. `is_nan` is the text before and after the number in the check, where NaN gives NULL. Otherwise NaN is below no bound, so it has reached them all.
#[must_use]
pub fn bucket_sql(bounds: u16, is_nan: Option<(&'static str, &'static str)>) -> Vec<Piece> {
    let mut pieces = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" IS NULL"),
    ];
    if let Some((open, close)) = is_nan {
        pieces.extend([
            Piece::Sql(" OR "),
            Piece::Sql(open),
            Piece::Operand(0),
            Piece::Sql(close),
        ]);
    }
    pieces.push(Piece::Sql(" THEN NULL"));
    for reached in 0..bounds {
        pieces.extend([
            Piece::Sql(" WHEN "),
            Piece::Operand(0),
            Piece::Sql(" < "),
            Piece::Operand(usize::from(reached) + 1),
            Piece::Sql(" THEN "),
            Piece::Number(reached.into()),
        ]);
    }
    pieces.extend([
        Piece::Sql(" ELSE "),
        Piece::Number(bounds.into()),
        Piece::Sql(" END"),
    ]);
    pieces
}
