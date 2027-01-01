//! `long_divide`: Databricks's SQL for a divide too wide to round twice.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits before the point that a divide of two such decimals keeps.
const MAX_QUOTIENT: u8 = 32;

/// Divides into a whole number of last decimals and rounds by the remainder. `SIGN` is avoided because it answers in floating point. `None` when a step could need more digits than a decimal holds.
pub(crate) fn long_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let scale = result.scale;
    let added = scale
        .checked_add(divisor.scale)?
        .checked_sub(dividend.scale)?;
    if dividend.precision.checked_add(added)? <= MAX_QUOTIENT {
        let mut pieces = vec![Piece::Sql("TRANSFORM(ARRAY(STRUCT(")];
        pieces.extend(whole(0, dividend, added)?);
        pieces.push(Piece::Sql(" AS n, "));
        pieces.extend(whole(1, divisor, 0)?);
        pieces.push(Piece::Sql(" AS d)), v -> CAST(CAST((v.n - v.n % v.d) / v.d + IF(ABS(v.n % v.d) >= ABS(v.d) - ABS(v.n % v.d), "));
        pieces.extend(rounded(result));
        return Some(pieces);
    }
    let dividend_zeros = divisor.scale.saturating_sub(dividend.scale);
    let divisor_zeros = dividend.scale.saturating_sub(divisor.scale);
    let dividend_digits = dividend.precision.checked_add(dividend_zeros)?;
    let divisor_digits = divisor.precision.checked_add(divisor_zeros)?;
    let quotient = dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?;
    if dividend_digits.max(divisor_digits) > MAX_PRECISION
        || dividend_digits.min(divisor_digits).checked_add(scale)? > MAX_PRECISION
        || quotient > MAX_QUOTIENT
    {
        return None;
    }
    let mut pieces = vec![Piece::Sql("TRANSFORM(TRANSFORM(ARRAY(STRUCT(")];
    pieces.extend(whole(0, dividend, dividend_zeros)?);
    pieces.push(Piece::Sql(" AS n, "));
    pieces.extend(whole(1, divisor, divisor_zeros)?);
    pieces.extend([
        Piece::Sql(" AS d)), v -> STRUCT(v.n, v.d, CAST(v.n % v.d || 'E"),
        Piece::Number(scale.into()),
        Piece::Sql("' AS DECIMAL(38,0)) AS x)), v -> CAST(CAST(CAST((v.n - v.n % v.d) / v.d || 'E"),
        Piece::Number(scale.into()),
        Piece::Sql("' AS DECIMAL(38,0)) + CAST((v.x - v.x % v.d) / v.d AS DECIMAL(38,0)) + IF(ABS(v.x % v.d) >= ABS(v.d) - ABS(v.x % v.d), "),
    ]);
    pieces.extend(rounded(result));
    Some(pieces)
}

/// The end of both forms: one more last decimal when the remainder asks for it, then the point put back.
fn rounded(result: DecimalType) -> [Piece; 7] {
    [
        Piece::Sql("IF((v.n < 0) = (v.d < 0), 1, -1), 0) AS DECIMAL(38,0)) || 'E-"),
        Piece::Number(result.scale.into()),
        Piece::Sql("' AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql(")))[0]"),
    ]
}

/// An operand without its point, then with `zeros` more zeros. Moving the point by text is exact.
fn whole(operand: usize, kind: DecimalType, zeros: u8) -> Option<Vec<Piece>> {
    let places = kind.scale.checked_add(zeros)?;
    if places == 0 {
        return Some(vec![
            Piece::Sql("CAST("),
            Piece::Operand(operand),
            Piece::Sql(" AS DECIMAL(38,0))"),
        ]);
    }
    Some(vec![
        Piece::Sql("CAST(CAST("),
        Piece::Operand(operand),
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql(")) || 'E"),
        Piece::Number(places.into()),
        Piece::Sql("' AS DECIMAL(38,0))"),
    ])
}
