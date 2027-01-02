//! `list_length`: PostgreSQL's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// It fails where a product is too close to zero or too large, so those squares are written as 0 and infinity. A sum of finite numbers that gets too large still fails. NaN and infinity come first, so the order does not matter to them.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => {
            "CASE WHEN # IS NULL THEN NULL WHEN array_position(#, NULL) IS NOT NULL THEN CAST('NULL in a list' || left(CAST(# AS text), 0) AS float8) WHEN 'NaN' = ANY(#) THEN 'NaN' WHEN 'Infinity' = ANY(#) OR '-Infinity' = ANY(#) THEN 'Infinity' ELSE (SELECT coalesce(sum(abs(x) ORDER BY i), 0) FROM unnest(#) WITH ORDINALITY AS t(x, i)) END"
        }
        LengthOf::Squares => {
            "CASE WHEN # IS NULL THEN NULL WHEN array_position(#, NULL) IS NOT NULL THEN CAST('NULL in a list' || left(CAST(# AS text), 0) AS float8) WHEN 'NaN' = ANY(#) THEN 'NaN' WHEN 'Infinity' = ANY(#) OR '-Infinity' = ANY(#) THEN 'Infinity' ELSE (SELECT sqrt(coalesce(sum(CASE WHEN abs(x) <= 1.5717277847026285e-162 THEN 0 WHEN abs(x) > 1.3407807929942596e154 THEN 'Infinity' ELSE x * x END ORDER BY i), 0)) FROM unnest(#) WITH ORDINALITY AS t(x, i)) END"
        }
        LengthOf::SquaresSum => {
            "CASE WHEN # IS NULL THEN NULL WHEN array_position(#, NULL) IS NOT NULL THEN CAST('NULL in a list' || left(CAST(# AS text), 0) AS float8) WHEN 'NaN' = ANY(#) THEN 'NaN' WHEN 'Infinity' = ANY(#) OR '-Infinity' = ANY(#) THEN 'Infinity' ELSE (SELECT coalesce(sum(CASE WHEN abs(x) <= 1.5717277847026285e-162 THEN 0 WHEN abs(x) > 1.3407807929942596e154 THEN 'Infinity' ELSE x * x END ORDER BY i), 0) FROM unnest(#) WITH ORDINALITY AS t(x, i)) END"
        }
        LengthOf::Largest => {
            "CASE WHEN # IS NULL THEN NULL WHEN array_position(#, NULL) IS NOT NULL THEN CAST('NULL in a list' || left(CAST(# AS text), 0) AS float8) ELSE (SELECT coalesce(max(nullif(abs(x), 'NaN')), 0) FROM unnest(#) AS t(x)) END"
        }
    };
    (past == PastFloat::ErrorOrZero).then(|| filled(sql))
}
