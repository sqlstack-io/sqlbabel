//! `exact_divide`: BigQuery's SQL for an exact divide.

use sqlbabel_tree::operations::main::settled_decimals::settled_decimals;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Digits a BIGNUMERIC always holds before the point.
const BIGNUMERIC_WHOLE: u8 = 38;
/// Decimals a BIGNUMERIC holds.
const BIGNUMERIC_SCALE: u8 = 38;
/// Digits a NUMERIC holds before the point.
const NUMERIC_WHOLE: u8 = 29;
/// Decimals a NUMERIC holds.
const NUMERIC_SCALE: u8 = 9;

/// BigQuery's own NUMERIC divide when it keeps the wanted decimals, which rounds once. Otherwise the divide keeps enough decimals that rounding a second time is safe. A BIGNUMERIC divide keeps 38 decimals. `None` when that is too few.
pub(crate) fn exact_divide(
    dividend: DecimalType,
    divisor: DecimalType,
    result: DecimalType,
    rounding: Rounding,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfAwayFromZero
        && result.scale == NUMERIC_SCALE
        && fits_numeric(dividend)
        && fits_numeric(divisor)
    {
        return Some(vec![
            Piece::Sql("CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS NUMERIC) / CAST("),
            Piece::Operand(1),
            Piece::Sql(" AS NUMERIC)"),
        ]);
    }
    if settled_decimals(dividend, divisor, result.scale)? > BIGNUMERIC_SCALE {
        return None;
    }
    let round = match rounding {
        Rounding::HalfAwayFromZero => "CAST(ROUND(CAST(",
        Rounding::Down | Rounding::Up => return None,
        Rounding::TowardZero => "CAST(TRUNC(CAST(",
        Rounding::HalfToEven => "CAST(ROUND(CAST(",
    };
    let kind = if fits_numeric(result) {
        ") AS NUMERIC)"
    } else {
        ") AS BIGNUMERIC)"
    };
    Some(vec![
        Piece::Sql(round),
        Piece::Operand(0),
        Piece::Sql(" AS BIGNUMERIC) / CAST("),
        Piece::Operand(1),
        Piece::Sql(" AS BIGNUMERIC), "),
        Piece::Number(result.scale.into()),
        Piece::Sql(if rounding == Rounding::HalfToEven {
            ", 'ROUND_HALF_EVEN'"
        } else {
            ""
        }),
        Piece::Sql(kind),
    ])
}

/// Whether a BIGNUMERIC has room before the point for every value of `kind`.
pub(crate) fn fits_bignumeric(kind: DecimalType) -> bool {
    kind.precision.saturating_sub(kind.scale) <= BIGNUMERIC_WHOLE
}

/// Whether a NUMERIC holds every value of `kind`.
pub(crate) fn fits_numeric(kind: DecimalType) -> bool {
    kind.scale <= NUMERIC_SCALE && kind.precision.saturating_sub(kind.scale) <= NUMERIC_WHOLE
}

/// Zero, which BigQuery reads as whichever decimal type is beside it.
pub(crate) fn zero(_: DecimalType) -> Vec<Piece> {
    vec![Piece::Number(0)]
}
