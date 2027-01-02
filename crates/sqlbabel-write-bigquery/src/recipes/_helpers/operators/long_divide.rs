//! `long_divide`: BigQuery's SQL for a divide too wide to round twice.

use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Digits a BIGNUMERIC always holds before the point, where the answer's last decimals are counted.
const BIGNUMERIC_WHOLE: u8 = 38;
/// Decimals a BIGNUMERIC holds.
const BIGNUMERIC_SCALE: u8 = 38;
/// Every zero a last decimal can start with.
const ZEROS: &str = "00000000000000000000000000000000000000";

/// Divides into a whole number of last decimals and rounds by the remainder. The divisor is made smaller rather than the dividend larger, because a BIGNUMERIC has decimals to spare. `None` when they run out.
pub(crate) fn long_divide(
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    if result.precision > BIGNUMERIC_WHOLE
        || result.scale.checked_add(divisor.scale)? > BIGNUMERIC_SCALE
    {
        return None;
    }
    let step = last_decimal(result.scale)?;
    let mut pieces = vec![Piece::Sql(
        "(SELECT (DIV(n, d) + IF(ABS(MOD(n, d)) >= ABS(d) - ABS(MOD(n, d)), SIGN(n) * SIGN(d), 0)) * BIGNUMERIC '",
    )];
    pieces.extend(step);
    pieces.extend([
        Piece::Sql("' FROM (SELECT CAST("),
        Piece::Operand(0),
        Piece::Sql(" AS BIGNUMERIC) AS n, CAST("),
        Piece::Operand(1),
        Piece::Sql(" AS BIGNUMERIC) * BIGNUMERIC '"),
    ]);
    pieces.extend(step);
    pieces.push(Piece::Sql("' AS d))"));
    Some(pieces)
}

/// One in the last of `scale` decimals.
fn last_decimal(scale: u8) -> Option<[Piece; 3]> {
    let (start, zeros) = match scale.checked_sub(1) {
        Some(zeros) => ("0.", zeros),
        None => ("", 0),
    };
    Some([
        Piece::Sql(start),
        Piece::Sql(ZEROS.get(..usize::from(zeros))?),
        Piece::Number(1),
    ])
}
